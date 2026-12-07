//! One Microsoft refresh per session, shared by the frontend command and the game launch.
//!
//! Both used to refresh on their own with the same refresh token. Callers are grouped by that
//! token: whoever arrives while it is being refreshed gets the same answer, and a successful
//! answer is reused for a short time, so a caller still holding the replaced token does not
//! spend it again. Only calls for the same session wait for each other.

use lyceris::auth::microsoft::MinecraftAccount;
use lyceris::error::Error;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// The sign-in is no longer valid: the player has to sign in again.
pub(crate) const SESSION_EXPIRED: &str = "MICROSOFT_SESSION_EXPIRED";
/// Network or provider trouble: the stored session stays as it is.
pub(crate) const AUTH_UNAVAILABLE: &str = "MICROSOFT_AUTH_UNAVAILABLE";

/// Measured with the monotonic clock, so a wrong system date does not affect it
const REUSE_FOR: Duration = Duration::from_secs(300);

type Outcome = Result<MinecraftAccount, String>;
type Slot = Arc<tokio::sync::Mutex<Option<(Instant, Outcome)>>>;

#[derive(Default)]
pub(crate) struct RefreshCoordinator {
    slots: Mutex<HashMap<String, Slot>>,
}

impl RefreshCoordinator {
    pub(crate) async fn run<F, Fut>(&self, refresh_token: &str, refresh: F) -> Outcome
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = Outcome>,
    {
        if refresh_token.is_empty() {
            return Err(format!("{SESSION_EXPIRED}: there is no refresh token"));
        }
        let arrived = Instant::now();
        let slot = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(refresh_token.to_string())
            .or_default()
            .clone();
        let mut last = slot.lock().await;
        if let Some((finished, outcome)) = last.as_ref() {
            let waited_for_it = *finished >= arrived;
            if waited_for_it || (outcome.is_ok() && finished.elapsed() < REUSE_FOR) {
                return outcome.clone();
            }
        }
        let outcome = refresh(refresh_token.to_string()).await;
        *last = Some((Instant::now(), outcome.clone()));
        outcome
    }
}

/// Error text for the frontend, starting with the code that says what happened
pub(crate) fn describe(error: &Error) -> String {
    let code = match error {
        Error::AuthRevoked(_) | Error::Authentication(_) => SESSION_EXPIRED,
        _ => AUTH_UNAVAILABLE,
    };
    format!("{code}: {error}")
}

static COORDINATOR: LazyLock<RefreshCoordinator> = LazyLock::new(Default::default);

pub(crate) async fn refresh_session(refresh_token: &str) -> Outcome {
    COORDINATOR
        .run(refresh_token, |token| async move {
            lyceris::auth::microsoft::refresh(token, &crate::auth_client())
                .await
                .map_err(|error| describe(&error))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn account(refresh: &str) -> MinecraftAccount {
        MinecraftAccount { refresh_token: refresh.into(), ..Default::default() }
    }

    async fn slow(calls: Arc<AtomicUsize>, outcome: Outcome) -> Outcome {
        calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(50)).await;
        outcome
    }

    #[tokio::test]
    async fn simultaneous_callers_share_one_refresh() {
        let coordinator = RefreshCoordinator::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let call = || coordinator.run("old", |_| slow(calls.clone(), Ok(account("new"))));
        let (a, b, c) = tokio::join!(call(), call(), call());
        for result in [a, b, c] {
            assert_eq!(result.unwrap().refresh_token, "new");
        }
        // A caller that still holds the replaced token afterwards
        assert_eq!(call().await.unwrap().refresh_token, "new");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_failure_is_shared_but_not_remembered() {
        let coordinator = RefreshCoordinator::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let call = || coordinator.run("old", |_| slow(calls.clone(), Err("down".into())));
        let (a, b) = tokio::join!(call(), call());
        assert!(a.is_err() && b.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(call().await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn one_account_does_not_wait_for_another() {
        let coordinator = RefreshCoordinator::default();
        let slow_one = coordinator.run("a", |_| std::future::pending());
        let other = coordinator.run("b", |_| async { Ok(account("b2")) });
        tokio::select! {
            _ = slow_one => unreachable!(),
            result = other => assert_eq!(result.unwrap().refresh_token, "b2"),
        }
    }

    #[test]
    fn only_a_refused_session_asks_to_sign_in_again() {
        assert!(describe(&Error::AuthRevoked("invalid_grant".into())).starts_with(SESSION_EXPIRED));
        assert!(describe(&Error::Authentication("rejected".into())).starts_with(SESSION_EXPIRED));
        assert!(describe(&Error::AuthUnavailable("429".into())).starts_with(AUTH_UNAVAILABLE));
    }
}
