pub mod cleanup;
pub mod downloader;
pub(crate) mod install_cancel;
pub(crate) mod game_session;
pub(crate) mod install_journal;
pub(crate) mod install_stage;
pub(crate) mod instance_fs;
pub mod net;
#[cfg(test)]
pub mod test_server;
#[cfg(test)]
pub mod tls_test_server;

pub use cleanup::{cleanup_temp_file};

/// Locks a mutex even when an earlier panic poisoned it. For small state that stays valid
/// after a panic (a set of ids, a channel sender) a poisoned lock must not turn into a second
/// panic that takes down whatever needed the state, like bringing the window back.
pub fn lock_or_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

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

#[cfg(test)]
mod lock_tests {
    use super::lock_or_recover;
    use std::sync::{Arc, Mutex};

    #[test]
    fn lock_or_recover_survives_a_poisoned_mutex() {
        let m = Arc::new(Mutex::new(vec![1]));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _guard = m2.lock().unwrap();
            panic!("poison the lock");
        })
        .join();
        assert!(m.lock().is_err(), "the mutex should be poisoned");
        lock_or_recover(&m).push(2);
        assert_eq!(*lock_or_recover(&m), vec![1, 2]);
    }
}
