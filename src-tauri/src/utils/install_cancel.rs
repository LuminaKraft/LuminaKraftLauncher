use anyhow::Result;

#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("INSTALL_CANCELLED")
    }
}

impl std::error::Error for Cancelled {}
use std::future::Future;
use tokio::sync::watch;

#[derive(Clone)]
pub struct InstallCancel(watch::Sender<bool>);

pub struct CancelOnDrop(pub InstallCancel);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.request();
    }
}

tokio::task_local! { static CANCELLATION: InstallCancel; }

impl InstallCancel {
    pub fn new() -> Self {
        Self(watch::channel(false).0)
    }

    pub fn current() -> Option<Self> {
        CANCELLATION.try_with(Clone::clone).ok()
    }

    pub fn request(&self) {
        self.0.send_replace(true);
    }

    pub fn check(&self) -> Result<()> {
        if *self.0.borrow() {
            Err(Cancelled.into())
        } else {
            Ok(())
        }
    }

    pub async fn run<T>(self, future: impl Future<Output = T>) -> T {
        CANCELLATION.scope(self, future).await
    }
}

pub fn check() -> Result<()> {
    InstallCancel::current().map_or(Ok(()), |cancel| cancel.check())
}

/// A library-owned writer cannot be interrupted safely. Wait for it to leave
/// the shared data consistent, then observe cancellation before continuing.
pub async fn finish_writer<T>(future: impl Future<Output = T>) -> Result<T> {
    let result = future.await;
    check()?;
    Ok(result)
}

/// Only wrap waits which cannot leave a disk writer in flight.
pub async fn interruptible<T>(future: impl Future<Output = T>) -> Result<T> {
    let Some(cancel) = InstallCancel::current() else {
        return Ok(future.await);
    };
    let mut signal = cancel.0.subscribe();
    tokio::select! {
        biased;
        _ = signal.wait_for(|requested| *requested) => Err(Cancelled.into()),
        result = future => Ok(result),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancellation_waits_for_a_library_owned_writer() {
        let cancel = InstallCancel::new();
        let (entered, writing) = tokio::sync::oneshot::channel();
        let (finish, release) = tokio::sync::oneshot::channel();
        let writer = tokio::spawn(cancel.clone().run(finish_writer(async move {
            entered.send(()).unwrap();
            release.await.unwrap();
        })));
        writing.await.unwrap();
        cancel.request();
        tokio::task::yield_now().await;
        assert!(!writer.is_finished());
        finish.send(()).unwrap();
        assert_eq!(
            writer.await.unwrap().unwrap_err().to_string(),
            "INSTALL_CANCELLED"
        );
    }
}
