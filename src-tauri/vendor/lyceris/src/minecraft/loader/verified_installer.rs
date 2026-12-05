use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use reqwest::{redirect::Policy, Client, StatusCode};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256, Sha512};
use tokio::io::AsyncWriteExt;

use crate::{
    minecraft::emitter::{Emitter, Event},
    Error, Result,
};

const MAX_INSTALLER_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PROFILE_BYTES: u64 = 8 * 1024 * 1024;

pub(super) fn validate_coordinate(version: &str) -> Result<()> {
    if version.len() > 160
        || !version.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b'+'))
    {
        return Err(Error::Fail("Invalid loader version".into()));
    }
    Ok(())
}

pub(super) struct VerifiedInstaller(tempfile::TempDir);

impl VerifiedInstaller {
    pub(super) fn path(&self) -> PathBuf {
        self.0.path().join("installer.jar")
    }
}

enum ExpectedDigest {
    Sha512(String),
    Sha256(String),
}

async fn read_digest(
    client: &Client,
    url: &str,
    suffix: &str,
    hex_length: usize,
) -> Result<Option<String>> {
    let mut response = client.get(format!("{url}.{suffix}")).send().await?;
    if matches!(response.status(), StatusCode::NOT_FOUND | StatusCode::GONE) {
        return Ok(None);
    }
    if response.status() != StatusCode::OK {
        return Err(Error::Download(response.status().to_string()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > 256 - body.len() {
            return Err(Error::Fail(format!(
                "Invalid {suffix} for loader installer"
            )));
        }
        body.extend_from_slice(&chunk);
    }
    let text = std::str::from_utf8(&body)
        .map_err(|_| Error::Fail(format!("Invalid {suffix} for loader installer")))?
        .trim();
    if text.len() != hex_length || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Fail(format!(
            "Invalid {suffix} for loader installer"
        )));
    }
    Ok(Some(text.to_ascii_lowercase()))
}

pub(super) async fn fetch(
    template: &str,
    version: &str,
    emitter: Option<&Emitter>,
) -> Result<VerifiedInstaller> {
    validate_coordinate(version)?;
    let url = template.replace("{loader_version}", version);
    let client = Client::builder()
        // The official repositories serve these exact versioned paths directly.
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .build()?;
    fetch_from(&client, &url, emitter).await
}

async fn fetch_from(
    client: &Client,
    url: &str,
    emitter: Option<&Emitter>,
) -> Result<VerifiedInstaller> {
    let expected = if let Some(hash) = read_digest(client, url, "sha512", 128).await? {
        ExpectedDigest::Sha512(hash)
    } else if let Some(hash) = read_digest(client, url, "sha256", 64).await? {
        ExpectedDigest::Sha256(hash)
    } else {
        return Err(Error::Fail(
            "Official SHA-512/SHA-256 missing for loader installer".into(),
        ));
    };

    let mut response = client.get(url).send().await?.error_for_status()?;
    if response.status() != StatusCode::OK
        || response
            .content_length()
            .is_some_and(|size| size > MAX_INSTALLER_BYTES)
    {
        return Err(Error::Fail("Unexpected loader installer response".into()));
    }
    let total = response.content_length();
    let installer = VerifiedInstaller(
        tempfile::Builder::new()
            .prefix("lyceris-loader-")
            .tempdir()?,
    );
    let part = installer.0.path().join("installer.part");
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
        .await?;
    let mut sha512 = Sha512::new();
    let mut sha256 = Sha256::new();
    let mut written = 0;
    let filename = url.rsplit('/').next().unwrap_or("installer.jar");
    let mut last_progress = Instant::now();
    while let Some(chunk) = response.chunk().await? {
        written += chunk.len() as u64;
        if written > MAX_INSTALLER_BYTES {
            return Err(Error::Fail(
                "Loader installer exceeds the download limit".into(),
            ));
        }
        match expected {
            ExpectedDigest::Sha512(_) => sha512.update(&chunk),
            ExpectedDigest::Sha256(_) => sha256.update(&chunk),
        }
        file.write_all(&chunk).await?;
        if let Some(emitter) =
            emitter.filter(|_| last_progress.elapsed() >= Duration::from_millis(250))
        {
            emitter
                .emit(
                    Event::SingleDownloadProgress,
                    (filename, written, total.unwrap_or(0)),
                )
                .await;
            last_progress = Instant::now();
        }
    }
    let valid = match expected {
        ExpectedDigest::Sha512(hash) => format!("{:x}", sha512.finalize()) == hash,
        ExpectedDigest::Sha256(hash) => format!("{:x}", sha256.finalize()) == hash,
    };
    if !valid || written == 0 || total.is_some_and(|size| size != written) {
        return Err(Error::Fail("Loader installer checksum mismatch".into()));
    }
    file.flush().await?;
    drop(file);
    tokio::fs::rename(part, installer.path()).await?;
    if let Some(emitter) = emitter {
        emitter
            .emit(Event::SingleDownloadProgress, (filename, written, written))
            .await;
    }
    Ok(installer)
}

pub(super) fn read_json<T: DeserializeOwned>(path: &Path, name: &str) -> Result<T> {
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    let entry = archive.by_name(name)?;
    if !entry.is_file() || entry.is_symlink() || entry.size() > MAX_PROFILE_BYTES {
        return Err(Error::Fail(format!("Invalid loader metadata: {name}")));
    }
    let mut bytes = Vec::new();
    entry.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PROFILE_BYTES {
        return Err(Error::Fail(format!(
            "Loader metadata exceeds the size limit: {name}"
        )));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::AsyncReadExt, net::TcpListener};

    async fn fixture(
        responses: Vec<(&'static str, u16, String)>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/installer.jar", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            for (resource, status, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await.unwrap());
                }
                assert!(String::from_utf8_lossy(&request).starts_with(&format!("GET {resource} ")));
                socket.write_all(format!(
                    "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()
                ).as_bytes()).await.unwrap();
            }
        });
        (url, task)
    }

    #[tokio::test]
    async fn checks_sha512_and_cleans_up_its_own_workspace() {
        let content = "synthetic JAR data";
        let digest = format!("{:x}", Sha512::digest(content));
        let (url, server) = fixture(vec![
            ("/installer.jar.sha512", 200, digest),
            ("/installer.jar", 200, content.into()),
        ])
        .await;
        let jar = fetch_from(&Client::new(), &url, None).await.unwrap();
        let path = jar.path();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        drop(jar);
        assert!(!path.exists());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn mismatched_sha256_after_absent_sha512_rejects_the_jar() {
        let (url, server) = fixture(vec![
            ("/installer.jar.sha512", 404, String::new()),
            (
                "/installer.jar.sha256",
                200,
                format!("{:x}", Sha256::digest("expected")),
            ),
            ("/installer.jar", 200, "changed".into()),
        ])
        .await;
        assert!(fetch_from(&Client::new(), &url, None).await.is_err());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn invalid_sha512_stops_before_requesting_the_jar() {
        let (url, server) =
            fixture(vec![("/installer.jar.sha512", 200, "bad format".into())]).await;
        assert!(fetch_from(&Client::new(), &url, None).await.is_err());
        server.await.unwrap();
    }
}
