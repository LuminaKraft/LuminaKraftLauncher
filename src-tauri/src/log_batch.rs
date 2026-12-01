//! Groups the game's console lines before they go to the frontend.
//!
//! While a big modpack loads, Minecraft writes hundreds of lines per second. Sending one
//! Tauri event per line meant one IPC message and one JS callback per line; the frontend
//! already re-renders at most every 250 ms (`useBatchedLogs`), so the per-line events were
//! pure overhead. Lines are now sent as `minecraft-log-batch-<id>` with a `Vec<String>`
//! at most every `MAX_WAIT` or `MAX_LINES` lines, whichever comes first.

use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::Instant;

/// Longest a line waits before it is sent
pub const MAX_WAIT: Duration = Duration::from_millis(100);
/// Biggest batch (keeps each event small when the game floods the log)
pub const MAX_LINES: usize = 200;

/// Reads lines until the sender side is dropped and calls `emit` with each batch, in order.
/// Never wakes up while there is nothing to send, so an idle game costs nothing.
pub async fn run_batcher<F>(mut rx: UnboundedReceiver<String>, max_lines: usize, max_wait: Duration, emit: F)
where
    F: Fn(Vec<String>),
{
    let mut batch: Vec<String> = Vec::new();
    let mut deadline = Instant::now();
    loop {
        let next = if batch.is_empty() {
            rx.recv().await
        } else {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(line) => line,
                Err(_) => {
                    emit(std::mem::take(&mut batch));
                    continue;
                }
            }
        };
        match next {
            Some(line) => {
                if batch.is_empty() {
                    deadline = Instant::now() + max_wait;
                }
                batch.push(line);
                if batch.len() >= max_lines {
                    emit(std::mem::take(&mut batch));
                }
            }
            None => {
                if !batch.is_empty() {
                    emit(batch);
                }
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::run_batcher;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Every batch the batcher emitted, in order
    type Batches = Arc<Mutex<Vec<Vec<String>>>>;

    fn collector() -> (Batches, impl Fn(Vec<String>)) {
        let batches = Arc::new(Mutex::new(Vec::new()));
        let sink = batches.clone();
        (batches, move |b: Vec<String>| sink.lock().unwrap().push(b))
    }

    #[tokio::test]
    async fn a_flood_of_lines_becomes_a_few_batches_in_order() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (batches, emit) = collector();
        for i in 0..1000 {
            tx.send(format!("line {i}")).unwrap();
        }
        drop(tx);
        run_batcher(rx, 200, Duration::from_secs(5), emit).await;

        let batches = batches.lock().unwrap();
        assert_eq!(batches.len(), 5, "1000 lines / 200 per batch");
        let all: Vec<String> = batches.iter().flatten().cloned().collect();
        assert_eq!(all.len(), 1000);
        assert_eq!(all[0], "line 0");
        assert_eq!(all[999], "line 999");
    }

    #[tokio::test]
    async fn a_few_lines_are_sent_after_the_wait_without_closing() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (batches, emit) = collector();
        let task = tokio::spawn(run_batcher(rx, 200, Duration::from_millis(20), emit));
        tx.send("a".to_string()).unwrap();
        tx.send("b".to_string()).unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(*batches.lock().unwrap(), vec![vec!["a".to_string(), "b".to_string()]]);

        tx.send("c".to_string()).unwrap();
        drop(tx);
        task.await.unwrap();
        assert_eq!(batches.lock().unwrap().last().unwrap(), &vec!["c".to_string()]);
    }

    #[tokio::test]
    async fn nothing_is_sent_when_the_game_writes_nothing() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let (batches, emit) = collector();
        drop(tx);
        run_batcher(rx, 200, Duration::from_millis(20), emit).await;
        assert!(batches.lock().unwrap().is_empty());
    }
}
