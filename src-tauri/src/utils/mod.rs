pub mod cleanup;
pub mod downloader;
pub mod net;
#[cfg(test)]
pub mod test_server;

pub use cleanup::{cleanup_temp_file};

/// Runs blocking work (reading or hashing files) on tokio's blocking pool, so a big file
/// doesn't stall the async tasks that share the runtime thread. `None` if the task panicked.
pub async fn blocking<T, F>(work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tokio::task::spawn_blocking(work).await.ok()
}

/// Test helper: how many times a 1 ms timer task fired while `work` ran on a single-threaded
/// runtime. Zero means `work` hogged the runtime thread; blocking work moved off it ticks.
#[cfg(test)]
pub async fn ticks_during<F: std::future::Future>(work: F) -> (F::Output, u32) {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    let ticks = Arc::new(AtomicU32::new(0));
    let ticker = tokio::spawn({
        let ticks = ticks.clone();
        async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                ticks.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    // Let the ticker start before the work begins
    tokio::task::yield_now().await;
    let out = work.await;
    ticker.abort();
    (out, ticks.load(Ordering::Relaxed))
}
