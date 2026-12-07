use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};
use std::time::Duration;
use reqwest::{Client, StatusCode, header};
use futures::StreamExt;
use tokio::io::AsyncWriteExt;

/// Attempts per URL before moving on to the next mirror
const MAX_RETRIES: u32 = 4;

/// Base wait between attempts; doubles every time (2 s, 4 s, 8 s...) up to MAX_BACKOFF
#[cfg(any(not(test), feature = "real-timings"))]
const BACKOFF_BASE: Duration = Duration::from_secs(2);
#[cfg(all(test, not(feature = "real-timings")))]
const BACKOFF_BASE: Duration = Duration::from_millis(10);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

fn backoff(attempt: u32) -> Duration {
    BACKOFF_BASE.saturating_mul(1u32 << attempt.min(5)).min(MAX_BACKOFF)
}

/// `backoff` spread by ±25 % (`unit` is 0.0..=1.0). The spread is applied after the cap, so
/// the longest wait is 1.25 × MAX_BACKOFF.
pub(crate) fn backoff_with(attempt: u32, unit: f32) -> Duration {
    backoff(attempt).mul_f32(0.75 + 0.5 * unit.clamp(0.0, 1.0))
}

/// A pseudo-random number in 0.0..1.0. Not for security: only to keep parallel retries from
/// all landing on the same instant. The counter makes two calls in the same clock tick differ
/// (Windows' clock is coarse).
fn random_unit() -> f32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
    // splitmix64
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// Wait before retry number `attempt` (0-based): exponential, capped and jittered
pub(crate) fn jittered_backoff(attempt: u32) -> Duration {
    backoff_with(attempt, random_unit())
}

/// Time a file may go without receiving a single byte (counting retries, mirrors and waits)
/// before it is given up as failed. Not a cap on total time: a big mod that keeps arriving
/// never trips it.
#[cfg(any(not(test), feature = "real-timings"))]
pub const IDLE_BUDGET: Duration = Duration::from_secs(90);
#[cfg(all(test, not(feature = "real-timings")))]
pub const IDLE_BUDGET: Duration = Duration::from_millis(300);

/// `IDLE_BUDGET`, except in the harness's install processes: they share the machine with the
/// rest of the suite, where a local answer can take longer than the shortened budget of the
/// tests. The budget's own tests keep the short one.
pub(crate) fn idle_budget() -> Duration {
    #[cfg(all(test, not(feature = "real-timings")))]
    if std::env::var_os("LK_HARNESS_ROOT").is_some() {
        return Duration::from_secs(3);
    }
    IDLE_BUDGET
}

#[cfg(any(not(test), feature = "real-timings"))]
const IDLE_POLL: Duration = Duration::from_secs(1);
#[cfg(all(test, not(feature = "real-timings")))]
const IDLE_POLL: Duration = Duration::from_millis(20);

/// Wait before asking again after the network failed (the connection may be coming back)
#[cfg(any(not(test), feature = "real-timings"))]
pub const NETWORK_WAIT: Duration = Duration::from_secs(5);
#[cfg(all(test, not(feature = "real-timings")))]
pub const NETWORK_WAIT: Duration = Duration::from_millis(20);

/// Wait before re-downloading a file whose hash did not match
#[cfg(any(not(test), feature = "real-timings"))]
pub const HASH_RETRY_WAIT: Duration = Duration::from_secs(2);
#[cfg(all(test, not(feature = "real-timings")))]
pub const HASH_RETRY_WAIT: Duration = Duration::from_millis(10);

/// Wait before the final pass over the files that failed for network reasons
#[cfg(any(not(test), feature = "real-timings"))]
pub(crate) const FINAL_PASS_WAIT: Duration = Duration::from_secs(10);
#[cfg(all(test, not(feature = "real-timings")))]
pub(crate) const FINAL_PASS_WAIT: Duration = Duration::from_millis(20);

/// Start of the error text when the budget runs out. Deliberately not one of the words that
/// `net::is_network_error_message` looks for: waiting for the network again would defeat it.
pub const IDLE_BUDGET_MESSAGE: &str = "Inactivity budget exhausted";

/// Last time a download made progress. Cloning shares the same clock.
#[derive(Clone)]
pub struct Activity {
    started: std::time::Instant,
    last_ms: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Activity {
    pub fn new() -> Self {
        Self { started: std::time::Instant::now(), last_ms: Default::default() }
    }

    /// Bytes arrived. Only data counts: a request that fails or hangs must not reset the clock
    pub fn touch(&self) {
        self.last_ms.store(self.started.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    }

    /// Time since the last `touch`
    pub fn idle(&self) -> Duration {
        let last = self.last_ms.load(std::sync::atomic::Ordering::Relaxed);
        self.started.elapsed().saturating_sub(Duration::from_millis(last))
    }
}

impl Default for Activity {
    fn default() -> Self {
        Self::new()
    }
}

/// `<file>.part`: where a download is written until it is complete
pub fn part_path_for(output_path: &Path) -> PathBuf {
    let mut name = output_path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    output_path.with_file_name(name)
}

/// Other servers that host the same file. CurseForge serves every file from both
/// edge.forgecdn.net and mediafilez.forgecdn.net, so one can stand in for the other.
pub fn mirrors_for(url: &str) -> Vec<String> {
    let mut urls = vec![url.to_string()];
    if let Ok(mut parsed) = reqwest::Url::parse(url) {
        let mirror = match parsed.host_str() {
            Some("edge.forgecdn.net") => Some("mediafilez.forgecdn.net"),
            Some("mediafilez.forgecdn.net") => Some("edge.forgecdn.net"),
            _ => None,
        };
        if let Some(mirror) = mirror {
            if parsed.set_host(Some(mirror)).is_ok() {
                urls.push(parsed.into());
            }
        }
    }
    urls
}

fn build_client() -> Result<Client> {
    // Idle timeout instead of a total one: a total cap made big ZIPs fail on slow
    // connections even while they were still downloading.
    Ok(Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0.0.0 Safari/537.36")
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        // Reuse connections between files (no DNS + TCP + TLS per mod), but drop idle ones
        // soon: on a flaky Wi-Fi a pooled connection is often dead by the time it is reused
        .pool_idle_timeout(Duration::from_secs(20))
        .tcp_keepalive(Duration::from_secs(30))
        .build()?)
}

/// The client every file download shares, so connections are reused instead of opening a
/// new one (DNS + TCP + TLS) for each mod. Tests build their own: each `#[tokio::test]` has
/// its own runtime and a pooled connection must not outlive it.
#[cfg(any(not(test), feature = "real-timings"))]
pub(crate) fn client() -> Result<Client> {
    static CLIENT: std::sync::OnceLock<Client> = std::sync::OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client.clone());
    }
    let built = build_client()?;
    Ok(CLIENT.get_or_init(|| built).clone())
}

#[cfg(all(test, not(feature = "real-timings")))]
pub(crate) fn client() -> Result<Client> {
    build_client()
}

/// Callback with (bytes so far, total if known)
fn client_for(urls: &[String]) -> Result<Client> {
    #[cfg(test)]
    if let Some(fixture) = crate::test_harness::active()? {
        let mut selected = None;
        for url in urls.iter().filter(|url| !url.is_empty()) {
            selected = Some(fixture.client(url)?);
        }
        return selected.ok_or_else(|| anyhow!("Empty download URL"));
    }
    #[cfg(not(test))]
    let _ = urls;
    client()
}

pub type TransferCallback<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

/// What a download reports to its caller
#[derive(Clone, Copy, Default)]
struct Hooks<'a> {
    /// Bytes arrived (keeps the inactivity budget alive)
    activity: Option<&'a Activity>,
    /// Bytes so far, for a progress bar
    progress: Option<TransferCallback<'a>>,
}

/// Stream a response body into `path` (appending when resuming), returning the bytes written
/// `base` is what the file already holds when appending, so the progress counts it too
async fn write_stream_to(response: reqwest::Response, path: &Path, append: bool, hooks: Hooks<'_>, base: u64, total: Option<u64>) -> Result<u64> {
    let mut file = if append {
        tokio::fs::OpenOptions::new().append(true).open(path).await?
    } else {
        tokio::fs::File::create(path).await?
    };
    let mut stream = response.bytes_stream();
    let mut written = 0u64;
    loop {
        let chunk = match await_network(stream.next(), hooks).await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => {
                let _ = file.flush().await;
                return Err(error);
            }
        };
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(e) => {
                // Keep what already arrived: the next attempt resumes from the .part's size
                let _ = file.flush().await;
                return Err(anyhow!("Failed to read chunk: {}", super::net::error_chain(&e)));
            }
        };
        file.write_all(&chunk).await?;
        written += chunk.len() as u64;
        if let Some(activity) = hooks.activity {
            activity.touch();
        }
        if let Some(progress) = hooks.progress {
            progress(base + written, total);
        }
    }
    file.flush().await?;
    Ok(written)
}

/// "bytes 100-999/1000" → (100, Some(1000))
fn parse_content_range(response: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let value = response.headers().get(header::CONTENT_RANGE)?.to_str().ok()?;
    let rest = value.strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

/// `Retry-After` as seconds or as an HTTP date, never more than a minute. `None` if unreadable.
pub(crate) fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    parse_retry_after(response.headers().get(header::RETRY_AFTER)?.to_str().ok()?, chrono::Utc::now())
}

fn parse_retry_after(value: &str, now: chrono::DateTime<chrono::Utc>) -> Option<Duration> {
    let value = value.trim();
    let secs = if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        value.parse().unwrap_or(u64::MAX)
    } else {
        let date = chrono::DateTime::parse_from_rfc2822(value).ok()?;
        u64::try_from((date.with_timezone(&chrono::Utc) - now).num_seconds()).unwrap_or(0)
    };
    Some(Duration::from_secs(secs.min(60)))
}

#[derive(Debug)]
pub struct CdnUnauthorized;

impl std::fmt::Display for CdnUnauthorized {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CF_CDN_UNAUTHORIZED")
    }
}

impl std::error::Error for CdnUnauthorized {}

#[derive(Debug)]
struct IdleTransfer;

impl std::fmt::Display for IdleTransfer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(IDLE_BUDGET_MESSAGE)
    }
}

impl std::error::Error for IdleTransfer {}

// Poll the inactivity budget only while waiting for the network, so expiry
// cannot drop a file writer or race with removal of its partial file.
async fn await_network<T>(future: impl std::future::Future<Output = T>, hooks: Hooks<'_>) -> Result<T> {
    let Some(activity) = hooks.activity else {
        return super::install_cancel::interruptible(future).await;
    };
    let transfer = super::install_cancel::interruptible(future);
    tokio::pin!(transfer);
    loop {
        tokio::select! {
            result = &mut transfer => return result,
            _ = tokio::time::sleep(IDLE_POLL) => {
                if activity.idle() >= idle_budget() {
                    return Err(IdleTransfer.into());
                }
            }
        }
    }
}

enum Failure {
    CdnUnauthorized,
    Terminal(anyhow::Error),
    /// The server answered with an error status (404, 500...): not a network problem.
    /// The number is how many requests were made to this URL before giving up.
    Http(StatusCode, u32),
    /// The server's certificate was rejected: only a different server (mirror) can help
    Certificate(String),
    /// Connection problem or cut download: the .part is kept to resume
    Network(String),
    /// Writing to disk failed (disk full, antivirus, permissions): retrying the
    /// download can't fix it, and it must not be reported as a network problem
    Disk(String),
}

impl Failure {
    /// Record how many attempts were made (only HTTP failures carry the count)
    fn after_attempts(self, attempts: u32) -> Self {
        match self {
            Failure::Http(status, _) => Failure::Http(status, attempts),
            other => other,
        }
    }
}

/// Whether asking again can help: timeouts, "slow down" and server-side errors.
/// 404/403/410 and the like are answers, not hiccups: retrying them only wastes time
/// (and a concurrency slot) before the next mirror gets its turn.
fn is_transient_status(status: StatusCode) -> bool {
    status == StatusCode::REQUEST_TIMEOUT
        || status == StatusCode::TOO_EARLY
        || status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

/// Download one URL into `part`, resuming what is already there, with growing waits
async fn download_from(client: &Client, url: &str, output: &Path, part: &Path, hooks: Hooks<'_>) -> Result<(), Failure> {
    let mut attempt = 0;
    loop {
        let existing = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
        let mut request = client.get(url);
        if existing > 0 {
            request = request.header(header::RANGE, format!("bytes={}-", existing));
        }

        let response = await_network(request.send(), hooks).await.map_err(Failure::Terminal)?;
        let (failure, wait) = match response {
            Err(e) => {
                let chain = super::net::error_chain(&e);
                if super::net::is_certificate_error_message(&chain) {
                    return Err(Failure::Certificate(chain));
                }
                (Failure::Network(chain), None)
            }
            Ok(response) if response.status() == StatusCode::RANGE_NOT_SATISFIABLE => {
                // Our partial file doesn't match the server's: start over
                let _ = tokio::fs::remove_file(part).await;
                (Failure::Network("could not resume, restarting".to_string()), Some(Duration::ZERO))
            }
            Ok(response) if !response.status().is_success() => {
                let status = response.status();
                if status == StatusCode::UNAUTHORIZED
                    && matches!(response.url().host_str(), Some("edge.forgecdn.net" | "mediafilez.forgecdn.net"))
                {
                    return Err(Failure::CdnUnauthorized);
                }
                if !is_transient_status(status) {
                    return Err(Failure::Http(status, attempt + 1));
                }
                let wait = if status == StatusCode::TOO_MANY_REQUESTS { retry_after(&response) } else { None };
                (Failure::Http(status, 0), wait)
            }
            Ok(response) if response.status() == StatusCode::PARTIAL_CONTENT
                && parse_content_range(&response).map(|(start, _)| start) != Some(existing) =>
            {
                // A 206 that doesn't continue our .part: writing it as the whole file would
                // corrupt it. Start over.
                let _ = tokio::fs::remove_file(part).await;
                (Failure::Network("server resumed from the wrong position, restarting".to_string()), Some(Duration::ZERO))
            }
            Ok(response) => {
                // 206 continues our .part; a 200 means the server ignored Range: start over
                let resuming = existing > 0 && response.status() == StatusCode::PARTIAL_CONTENT;
                let start = if resuming { existing } else { 0 };
                let expected_total = if resuming {
                    parse_content_range(&response)
                        .and_then(|(_, total)| total)
                        .or_else(|| response.content_length().map(|len| len + existing))
                } else {
                    response.content_length()
                };

                if let Some(progress) = hooks.progress {
                    progress(start, expected_total);
                }
                match write_stream_to(response, part, resuming, hooks, start, expected_total).await {
                    Ok(written) => {
                        let total = start + written;
                        match expected_total {
                            // An empty file is a valid answer (some packages ship empty files)
                            Some(expected) if total == expected => {
                                tokio::fs::rename(part, output).await.map_err(|e| Failure::Disk(e.to_string()))?;
                                return Ok(());
                            }
                            None if total > 0 => {
                                tokio::fs::rename(part, output).await.map_err(|e| Failure::Disk(e.to_string()))?;
                                return Ok(());
                            }
                            Some(expected) if total > expected => {
                                let _ = tokio::fs::remove_file(part).await;
                                (Failure::Network(format!("download larger than expected ({} of {} bytes)", total, expected)), None)
                            }
                            _ => (Failure::Network(format!("incomplete download ({} of {:?} bytes)", total, expected_total)), None),
                        }
                    }
                    // A file error (no space, blocked by an antivirus) is not worth retrying
                    Err(error) if error.is::<IdleTransfer>() || error.is::<super::install_cancel::Cancelled>() =>
                        return Err(Failure::Terminal(error)),
                    Err(e) if e.downcast_ref::<std::io::Error>().is_some() => return Err(Failure::Disk(e.to_string())),
                    Err(e) => (Failure::Network(e.to_string()), None),
                }
            }
        };

        // A resumed attempt that brought new bytes before failing was not a wasted try: the file
        // is closer to done. Only attempts that bring nothing count towards giving up, so a big
        // download over a connection that keeps dropping still finishes.
        let grew = existing > 0 && tokio::fs::metadata(part).await.map(|m| m.len() > existing).unwrap_or(false);
        if grew {
            attempt = 0;
        }
        attempt += 1;
        if attempt >= MAX_RETRIES {
            return Err(failure.after_attempts(attempt));
        }
        let reason = match &failure {
            Failure::CdnUnauthorized => CdnUnauthorized.to_string(),
            Failure::Terminal(error) => error.to_string(),
            Failure::Http(status, _) => format!("HTTP {}", status),
            Failure::Certificate(msg) | Failure::Network(msg) | Failure::Disk(msg) => msg.clone(),
        };
        // A server's own Retry-After is obeyed as given; only our guessed waits get jitter
        let wait = wait.unwrap_or_else(|| jittered_backoff(attempt - 1));
        println!("⚠️ Download of {} failed ({}), retrying in {:?} (attempt {}/{})",
            output.display(), reason, wait, attempt, MAX_RETRIES);
        await_network(tokio::time::sleep(wait), hooks).await.map_err(Failure::Terminal)?;
    }
}

/// Download a file, trying each URL in turn (mirrors) and resuming interrupted downloads.
/// The file is written to `<name>.part` and only renamed once complete, so an interrupted
/// download never leaves a truncated .jar/.zip where the game or the installer will use it.
/// With `keep_partial` the .part survives a final failure so a later call can resume it
/// (used for the big modpack ZIP, whose caller retries and cleans it up).
#[cfg(test)]
pub async fn download_file_from(urls: &[String], output_path: &Path, keep_partial: bool) -> Result<()> {
    download_file_from_client(&client_for(urls)?, urls, output_path, keep_partial, Hooks::default()).await
}

/// Like `download_file_from`, but gives up (deleting the `.part`) when `activity` shows no
/// bytes for `IDLE_BUDGET`. Use one `Activity` for everything done for a single file (retries,
/// hash re-downloads, waits) so the whole thing is bounded, not each round on its own.
pub async fn download_file_budgeted(urls: &[String], output_path: &Path, activity: &Activity) -> Result<()> {
    let client = client_for(urls)?;
    let hooks = Hooks { activity: Some(activity), progress: None };
    download_file_from_client(&client, urls, output_path, false, hooks).await
}

async fn download_file_from_client(
    client: &Client,
    urls: &[String],
    output_path: &Path,
    keep_partial: bool,
    hooks: Hooks<'_>,
) -> Result<()> {
    let urls: Vec<&String> = urls.iter().filter(|u| !u.is_empty()).collect();
    if urls.is_empty() {
        return Err(anyhow!("Empty download URL"));
    }
    if let Some(parent) = output_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = part_path_for(output_path);

    let mut last = None;
    for (i, url) in urls.iter().enumerate() {
        if i > 0 {
            println!("🔁 Trying mirror {} for {}", url, output_path.display());
            // A different server may not have the same partial bytes
            let _ = tokio::fs::remove_file(&part).await;
        }
        match download_from(client, url, output_path, &part, hooks).await {
            Ok(()) => return Ok(()),
            Err(Failure::CdnUnauthorized) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(CdnUnauthorized.into());
            }
            Err(Failure::Terminal(error)) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(error);
            }
            // Another mirror won't fix a full disk
            Err(Failure::Disk(reason)) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(anyhow!("DISK_WRITE_ERROR: could not save {}: {}", output_path.display(), reason));
            }
            Err(failure) => last = Some(failure),
        }
    }

    if !keep_partial {
        let _ = tokio::fs::remove_file(&part).await;
    }
    Err(match last {
        Some(Failure::CdnUnauthorized) => CdnUnauthorized.into(),
        Some(Failure::Terminal(error)) => error,
        Some(Failure::Http(status, attempts)) => anyhow!("Failed to download the file after {} attempts: HTTP {}", attempts, status),
        Some(Failure::Certificate(reason)) => anyhow!("{}: {}", super::net::CERTIFICATE_ERROR, reason),
        Some(Failure::Network(reason)) => anyhow!("Network error after {} attempts: {}", MAX_RETRIES, reason),
        Some(Failure::Disk(reason)) => anyhow!("DISK_WRITE_ERROR: could not save {}: {}", output_path.display(), reason),
        None => anyhow!("Download failed"),
    })
}

/// One reading of a transfer, ready to show
pub struct TransferSnapshot {
    pub done: u64,
    pub total: Option<u64>,
    pub bytes_per_s: u64,
}

/// Turns the stream of "bytes so far" into something fit for a progress bar: at most four
/// readings a second, with the speed measured over the last second or so (not the whole
/// download, which would hide a connection that just got slower).
pub struct TransferProgress {
    state: std::sync::Mutex<TransferState>,
}

struct TransferState {
    window_start: Option<(std::time::Instant, u64)>,
    last_emit: Option<std::time::Instant>,
    speed: f64,
}

impl Default for TransferProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl TransferProgress {
    const MIN_INTERVAL: Duration = Duration::from_millis(250);
    const SPEED_WINDOW: Duration = Duration::from_secs(1);

    pub fn new() -> Self {
        Self { state: std::sync::Mutex::new(TransferState { window_start: None, last_emit: None, speed: 0.0 }) }
    }

    /// Feed a reading; `Some` when it is time to show one
    pub fn sample(&self, done: u64, total: Option<u64>) -> Option<TransferSnapshot> {
        self.sample_at(std::time::Instant::now(), done, total)
    }

    fn sample_at(&self, now: std::time::Instant, done: u64, total: Option<u64>) -> Option<TransferSnapshot> {
        let mut state = self.state.lock().ok()?;
        let (window_time, window_bytes) = *state.window_start.get_or_insert((now, done));
        let elapsed = now.saturating_duration_since(window_time);
        if elapsed >= Self::SPEED_WINDOW {
            // A restart from zero (the server ignored Range) must not give a negative speed
            state.speed = done.saturating_sub(window_bytes) as f64 / elapsed.as_secs_f64();
            state.window_start = Some((now, done));
        }
        let due = state.last_emit.is_none_or(|last| now.saturating_duration_since(last) >= Self::MIN_INTERVAL);
        if !due {
            return None;
        }
        state.last_emit = Some(now);
        Some(TransferSnapshot { done, total, bytes_per_s: state.speed as u64 })
    }
}

/// "12.3 / 45.6 MB · 2.1 MB/s": numbers and units only, so it reads the same in any language
pub fn format_transfer(done: u64, total: Option<u64>, bytes_per_s: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mut text = match total {
        Some(total) if total > 0 => format!("{:.1} / {:.1} MB", done as f64 / MB, total as f64 / MB),
        _ => format!("{:.1} MB", done as f64 / MB),
    };
    if bytes_per_s > 0 {
        text.push_str(&format!(" · {:.1} MB/s", bytes_per_s as f64 / MB));
    }
    text
}

/// A file to try one more time at the end
#[derive(Clone)]
pub struct RetryJob {
    /// Whatever the caller uses to recognise the file again
    pub key: String,
    pub urls: Vec<String>,
    pub dest: PathBuf,
}

/// A last attempt, after everything else is done, for files that failed because of the
/// network. By then a Wi-Fi hiccup has usually passed, so most of them succeed and the player
/// doesn't have to retry by hand. `verify` checks each downloaded file (a failed check deletes
/// it). `verify` reads the file, so it runs on the blocking pool. Returns the keys of the
/// files that made it.
pub async fn retry_failed_downloads<V>(jobs: Vec<RetryJob>, concurrency: usize, verify: V) -> Result<std::collections::HashSet<String>>
where
    V: Fn(&RetryJob) -> bool + Send + Sync + 'static,
{
    use futures::StreamExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    if jobs.is_empty() {
        return Ok(Default::default());
    }
    super::install_cancel::interruptible(tokio::time::sleep(FINAL_PASS_WAIT)).await?;
    let verify = std::sync::Arc::new(verify);
    let denied = AtomicBool::new(false);
    let recovered = futures::stream::iter(jobs)
        .map(|job| {
            let verify = verify.clone();
            let denied = &denied;
            async move {
                if denied.load(Ordering::Acquire) || super::install_cancel::check().is_err() {
                    return None;
                }
                let activity = Activity::new();
                match download_file_budgeted(&job.urls, &job.dest, &activity).await {
                    Ok(()) => {
                        let for_check = job.clone();
                        if crate::utils::blocking(move || verify(&for_check)).await.unwrap_or(false) {
                            Some(job.key)
                        } else {
                            let _ = tokio::fs::remove_file(&job.dest).await;
                            None
                        }
                    }
                    Err(error) if error.is::<CdnUnauthorized>() => {
                        denied.store(true, Ordering::Release);
                        None
                    }
                    Err(_) => None,
                }
            }
        })
        .buffer_unordered(concurrency.max(1))
        .filter_map(|recovered| async move { recovered })
        .collect()
        .await;
    if denied.into_inner() {
        Err(CdnUnauthorized.into())
    } else {
        super::install_cancel::check()?;
        Ok(recovered)
    }
}

/// Download a file from a URL (plus its known mirrors) to a local path. Production code goes
/// through `download_file_budgeted`; the tests use this shorthand.
#[cfg(test)]
pub async fn download_file(url: &str, output_path: &Path) -> Result<()> {
    if url.is_empty() {
        return Err(anyhow!("Empty download URL"));
    }
    download_file_from(&mirrors_for(url), output_path, false).await
}

/// One resumable call, as `download_pack` makes it (tests only)
#[cfg(test)]
pub async fn download_file_resumable_with_progress(url: &str, output_path: &Path, on_progress: TransferCallback<'_>) -> Result<()> {
    let hooks = Hooks { activity: None, progress: Some(on_progress) };
    let urls = mirrors_for(url);
    download_file_from_client(&client_for(&urls)?, &urls, output_path, true, hooks).await
}

/// Rounds without the file growing before giving up, even if bytes keep arriving (a server
/// that ignores `Range` and restarts from zero every time)
const MAX_STALLED_ROUNDS: u32 = 20;

/// The modpack ZIP: resumes cuts and waits out network failures, reporting (bytes so far,
/// total) as data arrives. One inactivity budget covers requests, retries and waits, so a
/// silent server is given up after `IDLE_BUDGET` while a slow download is never cut.
pub async fn download_pack(
    url: &str,
    output_path: &Path,
    on_progress: TransferCallback<'_>,
    on_wait: &(dyn Fn() + Send + Sync),
) -> Result<()> {
    if url.is_empty() {
        return Err(anyhow!("Empty download URL"));
    }
    let urls = mirrors_for(url);
    let client = client_for(&urls)?;
    let activity = Activity::new();
    let part = part_path_for(output_path);
    let (mut longest, mut stalled_rounds) = (0u64, 0u32);
    loop {
        let hooks = Hooks { activity: Some(&activity), progress: Some(on_progress) };
        let error = match download_file_from_client(&client, &urls, output_path, true, hooks).await {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        super::install_cancel::check()?;
        let message = error.to_string();
        let silent = message.starts_with(IDLE_BUDGET_MESSAGE);
        if !silent && !super::net::is_network_error_message(&message) {
            return Err(error);
        }
        let length = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
        if length > longest {
            longest = length;
            stalled_rounds = 0;
        }
        stalled_rounds += 1;
        if silent || stalled_rounds >= MAX_STALLED_ROUNDS || activity.idle() >= idle_budget() {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(anyhow!("Network error: could not download the modpack, the connection made no progress: {}", message));
        }
        on_wait();
        super::install_cancel::interruptible(tokio::time::sleep(NETWORK_WAIT)).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use crate::utils::test_server::{spawn, Response};

    /// Request N gets `responses[min(N, last)]`.
    /// Each response is (declared Content-Length, body actually sent before closing).
    async fn serve(responses: Vec<(usize, Vec<u8>)>) -> (String, Arc<AtomicUsize>) {
        let server = spawn(move |req| {
            let (len, body) = &responses[req.index.min(responses.len() - 1)];
            if body.len() == *len {
                Response::Ok(body.clone())
            } else {
                Response::Cut { declared: *len, sent: body.clone() }
            }
        })
        .await;
        (server.url("/file.jar"), server.stats.requests.clone())
    }

    /// Server that honours Range: the first request is cut after `cut` bytes, later
    /// requests send the rest with 206. Records the Range header of each request.
    async fn serve_resumable(body: Vec<u8>, cut: usize) -> (String, Arc<Mutex<Vec<Option<String>>>>) {
        let server = spawn(move |req| match req.range_start() {
            Some(start) => Response::Partial { body: body.clone(), start },
            None => Response::Cut { declared: body.len(), sent: body[..cut].to_vec() },
        })
        .await;
        (server.url("/pack.zip"), server.stats.ranges.clone())
    }

    /// Server that always answers with an HTTP status and no body
    async fn serve_status(status: &'static str) -> (String, Arc<AtomicUsize>) {
        let code: u16 = status.split_whitespace().next().unwrap().parse().unwrap();
        let server = spawn(move |_| Response::Status { code, retry_after: None }).await;
        (server.url("/missing.jar"), server.stats.requests.clone())
    }

    fn temp_target(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lk-dl-test-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("mods").join("example.jar")
    }

    fn cleanup(target: &Path) {
        let _ = std::fs::remove_dir_all(target.parent().unwrap().parent().unwrap());
    }

    #[tokio::test]
    async fn complete_download_lands_at_final_path_without_part_file() {
        let body = b"PK-fake-jar-content".to_vec();
        let (url, _) = serve(vec![(body.len(), body.clone())]).await;
        let target = temp_target("ok");

        download_file(&url, &target).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert!(!part_path_for(&target).exists());
        cleanup(&target);
    }

    #[tokio::test]
    async fn interrupted_download_is_retried_and_then_succeeds() {
        let body = b"0123456789abcdef".to_vec();
        // first attempt is cut after 5 bytes, second is complete (server ignores Range)
        let (url, hits) = serve(vec![(body.len(), body[..5].to_vec()), (body.len(), body.clone())]).await;
        let target = temp_target("retry");

        download_file(&url, &target).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        cleanup(&target);
    }

    #[tokio::test]
    async fn interrupted_download_resumes_from_where_it_stopped() {
        let body: Vec<u8> = (0..200u8).collect();
        let (url, ranges) = serve_resumable(body.clone(), 80).await;
        let target = temp_target("resume");

        download_file(&url, &target).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        let ranges = ranges.lock().unwrap().clone();
        assert_eq!(ranges, vec![None, Some("bytes=80-".to_string())], "second request must only ask for the missing part");
        cleanup(&target);
    }

    // A connection that keeps dropping but keeps delivering must not run out of attempts: only
    // attempts that bring nothing new count towards giving up
    #[tokio::test]
    async fn a_download_that_keeps_progressing_is_not_given_up_after_four_cuts() {
        let body: Vec<u8> = (0..100u8).collect();
        // Every request brings 20 more bytes and is cut: 5 requests, more than MAX_RETRIES
        let server = spawn({
            let body = body.clone();
            move |req| match req.range_start() {
                Some(start) if start + 20 >= body.len() => Response::Partial { body: body.clone(), start },
                Some(start) => Response::PartialCut { body: body.clone(), start, len: 20 },
                None => Response::Cut { declared: body.len(), sent: body[..20].to_vec() },
            }
        })
        .await;
        let target = temp_target("progress-resets-retries");

        download_file(&server.url("/pack.jar"), &target).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert_eq!(server.stats.requests.load(Ordering::SeqCst), 5);
        cleanup(&target);
    }

    #[tokio::test]
    async fn always_truncated_download_fails_and_leaves_no_partial_jar() {
        let (url, hits) = serve(vec![(100, b"short".to_vec())]).await;
        let target = temp_target("fail");

        let err = download_file(&url, &target).await.unwrap_err().to_string();

        assert!(crate::utils::net::is_network_error_message(&err), "error should be retryable: {}", err);
        assert!(!target.exists(), "a truncated .jar must never be left in mods/");
        assert!(!part_path_for(&target).exists());
        assert_eq!(hits.load(Ordering::SeqCst), MAX_RETRIES as usize);
        cleanup(&target);
    }

    #[tokio::test]
    async fn resumable_download_keeps_the_partial_file_for_the_next_call() {
        let (url, _) = serve(vec![(100, b"short".to_vec())]).await;
        let target = temp_target("keep");

        assert!(download_file_resumable_with_progress(&url, &target, &|_, _| {}).await.is_err());
        assert!(part_path_for(&target).exists());
        assert!(!target.exists());
        cleanup(&target);
    }

    #[tokio::test]
    async fn http_errors_are_not_reported_as_network_errors() {
        let (url, hits) = serve_status("404 Not Found").await;
        let target = temp_target("404");

        let err = download_file(&url, &target).await.unwrap_err().to_string();

        assert!(err.contains("HTTP 404"), "{}", err);
        assert!(!crate::utils::net::is_network_error_message(&err), "{}", err);
        // A 404 is an answer, not a hiccup: asked once, not MAX_RETRIES times
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(err.contains("after 1 attempts"), "the message must count real attempts: {}", err);
        cleanup(&target);
    }

    #[tokio::test]
    async fn curseforge_cdn_401_stops_before_contacting_the_mirror() {
        for host in ["edge.forgecdn.net", "mediafilez.forgecdn.net"] {
            let (denied, denied_hits) = serve_status("401 Unauthorized").await;
            let (mirror, mirror_hits) = serve_status("200 OK").await;
            let mut denied = reqwest::Url::parse(&denied).unwrap();
            let address = denied.socket_addrs(|| None).unwrap()[0];
            denied.set_host(Some(host)).unwrap();
            let client = Client::builder().no_proxy().resolve(host, address).build().unwrap();
            let target = temp_target(host);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(part_path_for(&target), b"unpublished partial").unwrap();

            let urls = [denied.to_string(), mirror];
            let error = download_file_from_client(&client, &urls, &target, true, Hooks::default())
                .await
                .unwrap_err();

            assert!(error.is::<CdnUnauthorized>());
            assert_eq!(denied_hits.load(Ordering::SeqCst), 1);
            assert_eq!(mirror_hits.load(Ordering::SeqCst), 0);
            assert!(!part_path_for(&target).exists());
            assert!(!target.exists());
            cleanup(&target);
        }
    }

    #[tokio::test]
    async fn cancellation_interrupts_a_stalled_network_wait_without_publishing_a_file() {
        use crate::utils::install_cancel::{Cancelled, InstallCancel};

        let server = spawn(|_| Response::Hang).await;
        let target = temp_target("cancel-wait");
        let cancel = InstallCancel::new();
        let worker = tokio::spawn(cancel.clone().run({
            let url = server.url("/hang");
            let target = target.clone();
            async move { download_file_from(&[url], &target, false).await }
        }));
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while server.stats.requests.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();

        cancel.request();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), worker)
            .await.unwrap().unwrap();

        assert!(result.unwrap_err().is::<Cancelled>());
        assert!(!target.exists());
        assert!(!part_path_for(&target).exists());
        cleanup(&target);
    }

    #[tokio::test]
    async fn non_cdn_401_keeps_its_http_error() {
        let (url, hits) = serve_status("401 Unauthorized").await;
        let target = temp_target("proxy-401");

        let error = download_file_from(&[url], &target, false).await.unwrap_err();

        assert!(!error.is::<CdnUnauthorized>());
        assert!(error.to_string().contains("HTTP 401"));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        cleanup(&target);
    }

    #[tokio::test]
    async fn permanent_http_errors_skip_retries_and_go_to_the_next_mirror() {
        for status in ["403 Forbidden", "404 Not Found", "410 Gone"] {
            let (dead, dead_hits) = serve_status(status).await;
            let body = b"from-mirror".to_vec();
            let (good, _) = serve(vec![(body.len(), body.clone())]).await;
            let target = temp_target("perm");

            download_file_from(&[dead, good], &target, false).await.unwrap();

            assert_eq!(std::fs::read(&target).unwrap(), body);
            assert_eq!(dead_hits.load(Ordering::SeqCst), 1, "{} must not be retried", status);
            cleanup(&target);
        }
    }

    #[tokio::test]
    async fn server_errors_are_still_retried() {
        let (url, hits) = serve_status("503 Service Unavailable").await;
        let target = temp_target("503");

        let err = download_file(&url, &target).await.unwrap_err().to_string();

        assert_eq!(hits.load(Ordering::SeqCst), MAX_RETRIES as usize);
        assert!(err.contains(&format!("after {} attempts", MAX_RETRIES)), "{}", err);
        cleanup(&target);
    }

    #[tokio::test]
    async fn rate_limited_requests_wait_and_retry() {
        let body = b"after-the-429".to_vec();
        let server = spawn({
            let body = body.clone();
            move |req| if req.index == 0 {
                Response::Status { code: 429, retry_after: Some(0) }
            } else {
                Response::Ok(body.clone())
            }
        })
        .await;
        let target = temp_target("429");

        download_file(&server.url("/f.jar"), &target).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert_eq!(server.requests(), 2);
        cleanup(&target);
    }

    #[tokio::test]
    async fn a_shared_client_reuses_its_connection_for_every_file() {
        let body = b"mod-bytes".to_vec();
        let server = spawn({
            let body = body.clone();
            move |_| Response::Ok(body.clone())
        })
        .await;
        let client = build_client().unwrap();
        let target = temp_target("shared");
        let folder = target.parent().unwrap().to_path_buf();

        for i in 0..6 {
            let url = vec![server.url(&format!("/mod-{}.jar", i))];
            download_file_from_client(&client, &url, &folder.join(format!("mod-{}.jar", i)), false, Hooks::default()).await.unwrap();
        }

        assert_eq!(server.requests(), 6);
        assert_eq!(server.stats.connections.load(Ordering::SeqCst), 1, "six files, one connection (it used to be six)");
        cleanup(&target);
    }

    #[tokio::test]
    async fn a_server_that_never_answers_trips_the_inactivity_budget() {
        let server = spawn(|_| Response::Hang).await;
        let target = temp_target("hang");
        let activity = Activity::new();
        let started = std::time::Instant::now();

        let err = download_file_budgeted(&[server.url("/f.jar")], &target, &activity).await.unwrap_err().to_string();

        assert!(started.elapsed() < Duration::from_secs(5), "must not wait for the 30 s read timeout");
        assert!(err.starts_with(IDLE_BUDGET_MESSAGE), "{}", err);
        assert!(!crate::utils::net::is_network_error_message(&err), "must not send the caller back to wait for the network: {}", err);
        assert!(!target.exists() && !part_path_for(&target).exists());
        cleanup(&target);
    }

    #[tokio::test]
    async fn a_slow_download_that_keeps_arriving_is_not_cut_off() {
        // 200 bytes at 10 bytes / 20 ms = 400 ms in total, over the 300 ms budget, with gaps
        // far below it even on a loaded machine
        let body: Vec<u8> = (0..200u8).collect();
        let server = spawn({
            let body = body.clone();
            move |_| Response::Slow { body: body.clone(), chunk: 10, delay: Duration::from_millis(20) }
        })
        .await;
        let target = temp_target("slow");
        let activity = Activity::new();

        download_file_budgeted(&[server.url("/big.jar")], &target, &activity).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        cleanup(&target);
    }

    #[test]
    fn activity_reports_the_time_since_the_last_touch() {
        let activity = Activity::new();
        std::thread::sleep(Duration::from_millis(60));
        assert!(activity.idle() >= Duration::from_millis(50));
        activity.touch();
        assert!(activity.idle() < Duration::from_millis(40));
    }

    #[tokio::test]
    async fn the_final_pass_recovers_files_once_the_network_is_back() {
        let good = b"jar-bytes".to_vec();
        let seen = Arc::new(Mutex::new(std::collections::HashMap::<String, usize>::new()));
        // "/flaky.jar" is cut the first 4 times (every attempt of a first round); "/dead.jar" always
        let server = spawn({
            let (good, seen) = (good.clone(), seen.clone());
            move |req| {
                let n = {
                    let mut seen = seen.lock().unwrap();
                    let n = seen.entry(req.path.clone()).or_insert(0);
                    *n += 1;
                    *n
                };
                match req.path.as_str() {
                    "/flaky.jar" if n <= 4 => Response::Cut { declared: good.len(), sent: good[..3].to_vec() },
                    "/dead.jar" => Response::Cut { declared: good.len(), sent: good[..3].to_vec() },
                    _ => Response::Ok(good.clone()),
                }
            }
        })
        .await;
        let target = temp_target("final-pass");
        let folder = target.parent().unwrap().to_path_buf();
        let job = |name: &str| RetryJob {
            key: name.to_string(),
            urls: vec![server.url(&format!("/{}", name))],
            dest: folder.join(name),
        };
        // First round: both fail
        for name in ["flaky.jar", "dead.jar"] {
            assert!(download_file_from(&[server.url(&format!("/{}", name))], &folder.join(name), false).await.is_err());
        }

        let recovered = retry_failed_downloads(vec![job("flaky.jar"), job("dead.jar")], 2, |_| true).await.unwrap();

        assert_eq!(recovered, ["flaky.jar".to_string()].into_iter().collect());
        assert_eq!(std::fs::read(folder.join("flaky.jar")).unwrap(), good);
        assert!(!folder.join("dead.jar").exists(), "a file that still fails must leave nothing behind");
        cleanup(&target);
    }

    #[tokio::test]
    async fn the_final_pass_discards_files_that_fail_verification() {
        let server = spawn(|_| Response::Ok(b"wrong-content".to_vec())).await;
        let target = temp_target("final-verify");
        let folder = target.parent().unwrap().to_path_buf();
        let job = RetryJob { key: "a.jar".into(), urls: vec![server.url("/a.jar")], dest: folder.join("a.jar") };

        let recovered = retry_failed_downloads(vec![job], 1, |_| false).await.unwrap();

        assert!(recovered.is_empty());
        assert!(!folder.join("a.jar").exists());
        cleanup(&target);
    }

    #[tokio::test]
    async fn progress_counts_up_to_the_total_and_includes_a_resumed_part() {
        let body: Vec<u8> = (0..200u8).collect();
        let server = spawn({
            let body = body.clone();
            move |req| match req.range_start() {
                Some(start) => Response::Partial { body: body.clone(), start },
                None => Response::Ok(body.clone()),
            }
        })
        .await;
        let target = temp_target("progress");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(part_path_for(&target), &body[..60]).unwrap();
        let seen = Arc::new(Mutex::new(Vec::<(u64, Option<u64>)>::new()));
        let record = {
            let seen = seen.clone();
            move |done: u64, total: Option<u64>| seen.lock().unwrap().push((done, total))
        };

        download_file_resumable_with_progress(&server.url("/pack.zip"), &target, &record).await.unwrap();

        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.first(), Some(&(60, Some(200))), "it starts from the bytes already on disk, not from 0");
        assert_eq!(seen.last(), Some(&(200, Some(200))));
        assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "bytes only go up: {:?}", seen);
        assert_eq!(std::fs::read(&target).unwrap(), body);
        cleanup(&target);
    }

    #[test]
    fn transfer_readings_are_limited_to_four_a_second_with_a_recent_speed() {
        let meter = TransferProgress::new();
        let t0 = std::time::Instant::now();
        let mb = 1024 * 1024u64;
        assert!(meter.sample_at(t0, 0, Some(100 * mb)).is_some(), "the first reading is shown right away");
        assert!(meter.sample_at(t0 + Duration::from_millis(100), mb, Some(100 * mb)).is_none());
        assert!(meter.sample_at(t0 + Duration::from_millis(300), 2 * mb, Some(100 * mb)).is_some());
        // After a second the speed is measured: 4 MB in 1 s
        let shown = meter.sample_at(t0 + Duration::from_millis(1100), 4 * mb, Some(100 * mb)).unwrap();
        assert!(shown.bytes_per_s > 3 * mb && shown.bytes_per_s < 5 * mb, "{}", shown.bytes_per_s);
        // A restart from zero never gives a negative or huge speed
        let after_restart = meter.sample_at(t0 + Duration::from_millis(2300), 0, Some(100 * mb)).unwrap();
        assert_eq!(after_restart.bytes_per_s, 0);
    }

    #[test]
    fn transfers_are_shown_in_megabytes() {
        let mb = 1024 * 1024u64;
        assert_eq!(format_transfer(12 * mb + mb / 4, Some(45 * mb), 2 * mb), "12.2 / 45.0 MB · 2.0 MB/s");
        assert_eq!(format_transfer(5 * mb, None, 0), "5.0 MB");
        assert_eq!(format_transfer(0, Some(0), 0), "0.0 MB");
    }

    #[tokio::test]
    async fn falls_back_to_the_next_mirror() {
        let (bad, _) = serve_status("503 Service Unavailable").await;
        let body = b"from-mirror".to_vec();
        let (good, _) = serve(vec![(body.len(), body.clone())]).await;
        let target = temp_target("mirror");

        download_file_from(&[bad, good], &target, false).await.unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), body);
        cleanup(&target);
    }

    #[tokio::test]
    async fn repeated_network_cuts_still_allow_a_mirror() {
        let (cut, hits) = serve(vec![(20, Vec::new())]).await;
        let body = b"from-mirror".to_vec();
        let (mirror, mirror_hits) = serve(vec![(body.len(), body.clone())]).await;
        let target = temp_target("mirror-network-cut");

        download_file_from(&[cut, mirror], &target, false).await.unwrap();

        assert!(hits.load(Ordering::SeqCst) >= 1);
        assert_eq!(mirror_hits.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&target).unwrap(), body);
        cleanup(&target);
    }

    #[test]
    fn curseforge_files_have_a_mirror() {
        assert_eq!(
            mirrors_for("https://edge.forgecdn.net/files/1/2/a.jar"),
            vec!["https://edge.forgecdn.net/files/1/2/a.jar", "https://mediafilez.forgecdn.net/files/1/2/a.jar"]
        );
        assert_eq!(mirrors_for("https://cdn.modrinth.com/x.jar").len(), 1);
        let unrelated = "https://example.test/https://edge.forgecdn.net/files/a.jar";
        assert_eq!(mirrors_for(unrelated), [unrelated]);
    }

    #[test]
    fn waits_grow_and_are_capped() {
        assert!(backoff(1) > backoff(0));
        assert!(backoff(10) <= MAX_BACKOFF);
    }

    #[test]
    fn jitter_stays_within_25_percent_of_the_base() {
        for attempt in 0..8 {
            let base = backoff(attempt);
            assert_eq!(backoff_with(attempt, 0.0), base.mul_f32(0.75));
            assert_eq!(backoff_with(attempt, 1.0), base.mul_f32(1.25));
            let mid = backoff_with(attempt, 0.5);
            assert!(mid >= base.mul_f32(0.99) && mid <= base.mul_f32(1.01), "{:?} vs {:?}", mid, base);
        }
        assert!(backoff_with(10, 1.0) <= MAX_BACKOFF.mul_f32(1.25));
    }

    #[test]
    fn real_waits_differ_between_calls() {
        let base = backoff(3);
        let waits: Vec<Duration> = (0..30).map(|_| jittered_backoff(3)).collect();
        assert!(waits.iter().all(|w| *w >= base.mul_f32(0.75) && *w <= base.mul_f32(1.25)));
        let distinct: std::collections::HashSet<_> = waits.iter().collect();
        assert!(distinct.len() > 1, "ten parallel downloads must not all retry at the same instant");
    }
}

#[cfg(test)]
mod connectivity_tests {
    use super::*;
    use crate::utils::install_cancel::InstallCancel;
    use crate::utils::test_server::{spawn, Response};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// (result, times the player was told it is waiting for the network)
    async fn pack(url: &str, out: &Path) -> (Result<()>, usize) {
        let waits = AtomicUsize::new(0);
        let result = download_pack(url, out, &|_, _| {}, &|| {
            waits.fetch_add(1, Ordering::SeqCst);
        })
        .await;
        (result, waits.into_inner())
    }

    #[tokio::test]
    async fn a_rejected_certificate_is_final_and_not_a_network_blip() {
        let (url, hits) = crate::utils::tls_test_server::spawn_untrusted().await;
        let dir = tempfile::tempdir().unwrap();
        let (result, waits) = pack(&url, &dir.path().join("pack.zip")).await;
        let error = result.unwrap_err().to_string();
        assert!(error.starts_with(super::super::net::CERTIFICATE_ERROR), "{error}");
        assert!(!super::super::net::is_network_error_message(&error));
        assert_eq!((hits.load(Ordering::SeqCst), waits), (1, 0), "{error}");
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none(), "nothing is left behind");
    }

    #[tokio::test]
    async fn a_silent_server_is_given_up_after_one_shared_budget() {
        let server = spawn(|_| Response::Hang).await;
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let (result, _) = pack(&server.url("/pack.zip"), &dir.path().join("pack.zip")).await;
        assert!(result.unwrap_err().to_string().starts_with("Network error"));
        assert_eq!(server.requests(), 1);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[tokio::test]
    async fn a_server_that_keeps_failing_does_not_multiply_retries() {
        let server = spawn(|_| Response::Status { code: 503, retry_after: None }).await;
        let dir = tempfile::tempdir().unwrap();
        let (result, _) = pack(&server.url("/pack.zip"), &dir.path().join("pack.zip")).await;
        assert!(result.unwrap_err().to_string().starts_with("Network error"));
        assert!(server.requests() <= (MAX_STALLED_ROUNDS * MAX_RETRIES) as usize, "{}", server.requests());
    }

    #[tokio::test]
    async fn a_slow_download_longer_than_the_budget_completes() {
        let body = vec![7u8; 60];
        let server = spawn({
            let body = body.clone();
            move |_| Response::Slow { body: body.clone(), chunk: 5, delay: Duration::from_millis(60) }
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("pack.zip");
        let started = std::time::Instant::now();
        pack(&server.url("/pack.zip"), &out).await.0.unwrap();
        assert!(started.elapsed() > IDLE_BUDGET, "{:?}", started.elapsed());
        assert_eq!(std::fs::read(out).unwrap(), body);
    }

    #[tokio::test]
    async fn cancelling_stops_the_pack_download_at_once() {
        let server = spawn(|_| Response::Status { code: 429, retry_after: Some(60) }).await;
        let dir = tempfile::tempdir().unwrap();
        let cancel = InstallCancel::new();
        let stop = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            stop.request();
        });
        let started = std::time::Instant::now();
        let (result, _) = cancel.run(pack(&server.url("/pack.zip"), &dir.path().join("pack.zip"))).await;
        assert_eq!(result.unwrap_err().to_string(), "INSTALL_CANCELLED");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn retry_after_accepts_seconds_and_dates_within_a_minute() {
        let now = chrono::DateTime::parse_from_rfc2822("Wed, 21 Oct 2026 07:28:00 GMT").unwrap().with_timezone(&chrono::Utc);
        let secs = |value| parse_retry_after(value, now).map(|d| d.as_secs());
        assert_eq!(secs("5"), Some(5));
        assert_eq!(secs(" 0 "), Some(0));
        assert_eq!(secs("3600"), Some(60));
        assert_eq!(secs("99999999999999999999999"), Some(60));
        assert_eq!(secs("Wed, 21 Oct 2026 07:28:20 GMT"), Some(20));
        assert_eq!(secs("Wed, 21 Oct 2026 09:00:00 GMT"), Some(60));
        assert_eq!(secs("Wed, 21 Oct 2026 07:00:00 GMT"), Some(0));
        for invalid in ["", "-1", "1.5", "soon"] {
            assert_eq!(secs(invalid), None, "{invalid}");
        }
    }
}
