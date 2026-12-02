//! Local HTTP server to test downloads against a bad network (tests only).
//!
//! The old per-test helpers served one request at a time and always closed the connection,
//! so they could not show connection reuse or real concurrency. This one is async,
//! speaks keep-alive, and a handler decides the answer to every request: a good body, a
//! `Range` answer (206), a cut connection, a 429/503, a throttled body or silence.
//! It runs inside the test's own Tokio runtime, so it dies with the test.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// What the handler gets to know about a request
pub struct Request {
    /// 0-based position among all requests the server has received
    pub index: usize,
    pub path: String,
    /// Raw `Range` header value, e.g. `bytes=80-`
    pub range: Option<String>,
    /// Request body (POST), as sent
    pub body: Vec<u8>,
}

impl Request {
    /// Start offset of a `Range: bytes=N-` header
    pub fn range_start(&self) -> Option<usize> {
        self.range.as_deref()?.strip_prefix("bytes=")?.trim_end_matches('-').parse().ok()
    }
}

pub enum Response {
    /// 200 with the whole body
    Ok(Vec<u8>),
    /// 206 with `body[start..]` and a matching Content-Range
    Partial { body: Vec<u8>, start: usize },
    /// 200 that promises `declared` bytes, sends `sent` and drops the connection
    Cut { declared: usize, sent: Vec<u8> },
    /// 206 from `start` that promises the rest of `body` but sends only `len` bytes, then drops
    /// the connection (a resumed download cut again)
    PartialCut { body: Vec<u8>, start: usize, len: usize },
    /// An error status with no body (and an optional Retry-After, in seconds)
    Status { code: u16, retry_after: Option<u64> },
    /// 200 with the whole body written in `chunk`-byte pieces, `delay` apart
    Slow { body: Vec<u8>, chunk: usize, delay: Duration },
    /// Accept the request and never answer
    Hang,
}

type Handler = dyn Fn(&Request) -> Response + Send + Sync;

/// Counters to assert on
#[derive(Default)]
pub struct Stats {
    /// TCP connections accepted (and kept)
    pub connections: AtomicUsize,
    /// HTTP requests received
    pub requests: Arc<AtomicUsize>,
    /// Connections dropped because of `max_connections`
    pub rejected: AtomicUsize,
    /// Highest number of connections open at the same time
    pub max_open: AtomicUsize,
    open: AtomicUsize,
    /// `Range` header of every request, in order
    pub ranges: Arc<Mutex<Vec<Option<String>>>>,
}

pub struct TestServer {
    pub addr: std::net::SocketAddr,
    pub stats: Arc<Stats>,
}

impl TestServer {
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    pub fn requests(&self) -> usize {
        self.stats.requests.load(Ordering::SeqCst)
    }
}

/// Start a server whose answers come from `handler`
pub async fn spawn<F>(handler: F) -> TestServer
where
    F: Fn(&Request) -> Response + Send + Sync + 'static,
{
    spawn_limited(None, handler).await
}

/// Like `spawn`, but connections beyond `max_connections` open at once are dropped, the way
/// a struggling server or a router does when it is flooded
pub async fn spawn_limited<F>(max_connections: Option<usize>, handler: F) -> TestServer
where
    F: Fn(&Request) -> Response + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    let stats = Arc::new(Stats::default());
    let handler: Arc<Handler> = Arc::new(handler);

    let accept_stats = stats.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { return };
            let open = accept_stats.open.fetch_add(1, Ordering::SeqCst) + 1;
            if max_connections.is_some_and(|max| open > max) {
                accept_stats.open.fetch_sub(1, Ordering::SeqCst);
                accept_stats.rejected.fetch_add(1, Ordering::SeqCst);
                drop(stream);
                continue;
            }
            accept_stats.connections.fetch_add(1, Ordering::SeqCst);
            accept_stats.max_open.fetch_max(open, Ordering::SeqCst);
            tokio::spawn(serve_connection(stream, handler.clone(), accept_stats.clone()));
        }
    });

    TestServer { addr, stats }
}

/// Decrements the open-connection counter when the connection task ends
struct OpenGuard(Arc<Stats>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

fn head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn serve_connection(mut stream: TcpStream, handler: Arc<Handler>, stats: Arc<Stats>) {
    let _guard = OpenGuard(stats.clone());
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let end = loop {
            if let Some(end) = head_end(&buf) {
                break end;
            }
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        };
        let head = String::from_utf8_lossy(&buf[..end]).to_string();
        let header = |name: &str| -> Option<String> {
            head.lines()
                .skip(1)
                .find(|l| l.to_ascii_lowercase().starts_with(&format!("{}:", name)))
                .and_then(|l| l.split_once(':').map(|(_, v)| v.trim().to_string()))
        };
        let path = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
        let range = header("range");
        let content_length: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);

        // Take the whole request (head + body) out of the buffer so the next one starts clean
        while buf.len() < end + 4 + content_length {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let body = buf[end + 4..end + 4 + content_length].to_vec();
        buf.drain(..end + 4 + content_length);

        let index = stats.requests.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut ranges) = stats.ranges.lock() {
            ranges.push(range.clone());
        }

        let response = handler(&Request { index, path, range, body });
        if !write_response(&mut stream, response).await {
            return;
        }
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        404 => "Not Found",
        403 => "Forbidden",
        410 => "Gone",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Status",
    }
}

/// Write the response; `false` means the connection must be closed afterwards
async fn write_response(stream: &mut TcpStream, response: Response) -> bool {
    let result: std::io::Result<bool> = async {
        match response {
            Response::Ok(body) => {
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                stream.write_all(head.as_bytes()).await?;
                stream.write_all(&body).await?;
                Ok(true)
            }
            Response::Partial { body, start } => {
                let rest = &body[start.min(body.len())..];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\n\r\n",
                    rest.len(), start, body.len().saturating_sub(1), body.len()
                );
                stream.write_all(head.as_bytes()).await?;
                stream.write_all(rest).await?;
                Ok(true)
            }
            Response::PartialCut { body, start, len } => {
                let start = start.min(body.len());
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\n\r\n",
                    body.len() - start, start, body.len().saturating_sub(1), body.len()
                );
                stream.write_all(head.as_bytes()).await?;
                stream.write_all(&body[start..(start + len).min(body.len())]).await?;
                stream.flush().await?;
                Ok(false)
            }
            Response::Cut { declared, sent } => {
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", declared);
                stream.write_all(head.as_bytes()).await?;
                stream.write_all(&sent).await?;
                stream.flush().await?;
                Ok(false)
            }
            Response::Status { code, retry_after } => {
                let retry = retry_after.map(|s| format!("Retry-After: {}\r\n", s)).unwrap_or_default();
                let head = format!("HTTP/1.1 {} {}\r\nContent-Length: 0\r\n{}\r\n", code, reason(code), retry);
                stream.write_all(head.as_bytes()).await?;
                Ok(true)
            }
            Response::Slow { body, chunk, delay } => {
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                stream.write_all(head.as_bytes()).await?;
                for piece in body.chunks(chunk.max(1)) {
                    stream.write_all(piece).await?;
                    stream.flush().await?;
                    tokio::time::sleep(delay).await;
                }
                Ok(true)
            }
            Response::Hang => {
                std::future::pending::<()>().await;
                Ok(false)
            }
        }
    }
    .await;
    result.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::Client;

    #[tokio::test]
    async fn keep_alive_client_reuses_one_connection() {
        let server = spawn(|_| Response::Ok(b"hello".to_vec())).await;
        let client = Client::new();
        for _ in 0..5 {
            let body = client.get(server.url("/a")).send().await.unwrap().bytes().await.unwrap();
            assert_eq!(&body[..], b"hello");
        }
        assert_eq!(server.requests(), 5);
        assert_eq!(server.stats.connections.load(Ordering::SeqCst), 1, "one client must reuse its connection");
    }

    #[tokio::test]
    async fn a_new_client_per_request_opens_a_connection_each_time() {
        let server = spawn(|_| Response::Ok(b"x".to_vec())).await;
        for _ in 0..3 {
            let client = Client::new();
            client.get(server.url("/a")).send().await.unwrap().bytes().await.unwrap();
        }
        assert_eq!(server.stats.connections.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn serves_ranges_and_records_them() {
        let body: Vec<u8> = (0..100u8).collect();
        let b = body.clone();
        let server = spawn(move |req| match req.range_start() {
            Some(start) => Response::Partial { body: b.clone(), start },
            None => Response::Ok(b.clone()),
        })
        .await;
        let client = Client::new();
        let resp = client.get(server.url("/f")).header("Range", "bytes=60-").send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 206);
        assert_eq!(&resp.bytes().await.unwrap()[..], &body[60..]);
        assert_eq!(server.stats.ranges.lock().unwrap().clone(), vec![Some("bytes=60-".to_string())]);
    }

    #[tokio::test]
    async fn connections_over_the_limit_are_dropped() {
        let server = spawn_limited(Some(1), |_| Response::Hang).await;
        // Two sockets at once: the second one must be dropped by the server
        let first = TcpStream::connect(server.addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut second = TcpStream::connect(server.addr).await.unwrap();
        let mut byte = [0u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(2), second.read(&mut byte)).await;
        assert!(matches!(read, Ok(Ok(0)) | Ok(Err(_))), "second connection should be closed by the server");
        assert_eq!(server.stats.rejected.load(Ordering::SeqCst), 1);
        assert_eq!(server.stats.max_open.load(Ordering::SeqCst), 1);
        drop(first);
    }

    #[tokio::test]
    async fn post_bodies_are_read_and_do_not_break_the_next_request() {
        let server = spawn(|req| Response::Ok(req.body.clone())).await;
        let client = Client::new();
        for payload in ["{\"a\":1}", "second body"] {
            let echoed = client.post(server.url("/p")).body(payload).send().await.unwrap().text().await.unwrap();
            assert_eq!(echoed, payload);
        }
        assert_eq!(server.stats.connections.load(Ordering::SeqCst), 1, "both POSTs on one keep-alive connection");
    }

    #[tokio::test]
    async fn handler_can_route_by_path() {
        let server = spawn(|req| match req.path.as_str() {
            "/a" => Response::Ok(b"A".to_vec()),
            _ => Response::Status { code: 404, retry_after: None },
        })
        .await;
        let client = Client::new();
        assert_eq!(client.get(server.url("/a")).send().await.unwrap().status().as_u16(), 200);
        assert_eq!(client.get(server.url("/b")).send().await.unwrap().status().as_u16(), 404);
    }

    #[tokio::test]
    async fn slow_responses_arrive_complete_but_late() {
        let body = vec![7u8; 40];
        let server = spawn({
            let body = body.clone();
            move |_| Response::Slow { body: body.clone(), chunk: 10, delay: Duration::from_millis(40) }
        })
        .await;
        let started = std::time::Instant::now();
        let got = Client::new().get(server.url("/slow")).send().await.unwrap().bytes().await.unwrap();
        assert_eq!(&got[..], &body[..]);
        assert!(started.elapsed() >= Duration::from_millis(120), "4 chunks 40 ms apart cannot arrive faster");
    }

    #[tokio::test]
    async fn status_and_retry_after_are_sent() {
        let server = spawn(|_| Response::Status { code: 429, retry_after: Some(7) }).await;
        let resp = Client::new().get(server.url("/f")).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 429);
        assert_eq!(resp.headers().get("retry-after").unwrap(), "7");
    }
}
