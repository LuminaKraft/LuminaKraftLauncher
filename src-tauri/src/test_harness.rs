//! Process-owned fixtures for isolated libtest children.
use anyhow::{bail, ensure, Context, Result};
use reqwest::{Client, Url};
use std::io::Read;
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

pub const MARKER: &str = "LK_LOCAL_TEST_HARNESS_V1";
const MODE: &str = "LK_HARNESS_CHILD";
const ALIASES: [&str; 2] = ["edge.forgecdn.net", "mediafilez.forgecdn.net"];

pub struct Fixture {
    pub root: PathBuf,
    pub space: Option<u64>,
    port: Option<u16>,
    extraction_failure: Option<std::io::ErrorKind>,
}

static FIXTURE: OnceLock<Fixture> = OnceLock::new();

pub fn active() -> Result<Option<&'static Fixture>> {
    if std::env::var_os(MODE).is_none() {
        return Ok(None);
    }
    FIXTURE
        .get()
        .map(Some)
        .context("Harness fixture was not initialized")
}

pub fn initialize(port: Option<u16>, space: Option<u64>) -> Result<&'static Fixture> {
    let nonce = std::env::var(MODE)?;
    let raw = PathBuf::from(std::env::var_os("LK_HARNESS_ROOT").context("Missing fixture root")?);
    let root = raw.canonicalize()?;
    let temp = std::env::temp_dir().canonicalize()?;
    let name = raw.file_name().context("Missing fixture directory name")?;
    let parent = raw
        .parent()
        .context("Missing fixture parent")?
        .canonicalize()?;
    ensure!(
        raw.is_absolute() && parent == temp && root == temp.join(name),
        "Invalid temporary root"
    );
    ensure!(
        root.file_name()
            .and_then(|part| part.to_str())
            .is_some_and(|part| part.starts_with("lk-harness-")),
        "Unexpected fixture directory name"
    );
    let directory =
        crate::utils::instance_fs::Directory::root(&temp)?.dir(Path::new(name), false)?;
    let mut marker = String::new();
    directory
        .read(Path::new(".lk-test-owner"))?
        .take(256)
        .read_to_string(&mut marker)?;
    ensure!(
        marker == format!("{MARKER}:{nonce}"),
        "Invalid fixture owner marker"
    );
    let extraction_failure = match std::env::var("LK_HARNESS_CASE").as_deref() {
        Ok("write-permission") => Some(std::io::ErrorKind::PermissionDenied),
        Ok("write-space") => Some(std::io::ErrorKind::StorageFull),
        _ => None,
    };
    FIXTURE
        .set(Fixture {
            root,
            port,
            space,
            extraction_failure,
        })
        .map_err(|_| anyhow::anyhow!("Fixture already initialized"))?;
    active()?.context("Harness mode is disabled")
}

pub fn copy_fixture_entry(
    reader: &mut impl std::io::Read,
    writer: &mut impl std::io::Write,
) -> std::io::Result<u64> {
    let fixture = active().map_err(std::io::Error::other)?;
    if let Some(kind) = fixture.and_then(|fixture| fixture.extraction_failure) {
        let mut first_byte = [0];
        reader.read_exact(&mut first_byte)?;
        writer.write_all(&first_byte)?;
        return Err(std::io::Error::new(
            kind,
            "Injected fixture extraction write failure",
        ));
    }
    std::io::copy(reader, writer)
}

impl Fixture {
    fn check(&self, url: &Url) -> Result<()> {
        ensure!(
            url.scheme() == "http"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_some()
                && url.port() == self.port
                && url
                    .host_str()
                    .is_some_and(|host| host == "127.0.0.1" || ALIASES.contains(&host)),
            "Harness refused a destination outside its HTTP fixture"
        );
        Ok(())
    }

    pub fn url(&self, path: &str) -> Result<String> {
        let port = self.port.context("Harness HTTP transport is unavailable")?;
        Ok(format!("http://127.0.0.1:{port}{path}"))
    }

    pub fn client(&'static self, url: &str) -> Result<Client> {
        self.check(&Url::parse(url)?)?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port.unwrap()));
        let mut builder = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 || self.check(attempt.url()).is_err() {
                    return attempt.error("Harness refused redirect");
                }
                attempt.follow()
            }));
        for alias in ALIASES {
            builder = builder.resolve(alias, address);
        }
        Ok(builder.build()?)
    }

    pub fn contains(&self, path: &Path) -> Result<()> {
        if !path.canonicalize()?.starts_with(&self.root) {
            bail!("Harness refused a path outside the fixture");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
