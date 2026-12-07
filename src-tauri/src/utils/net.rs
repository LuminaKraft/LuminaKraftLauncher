//! Shared helpers to tell transient network failures apart from real errors.
//!
//! The retry loops used to look for strings like "TIMEDOUT" or "dns", but reqwest 0.12 only
//! says "error sending request for url (...)" at the top level and keeps the real cause
//! (timeout, connection reset, DNS) in its `source()` chain, which `to_string()` drops.
//! So the "wait for the network" paths almost never triggered and a Wi-Fi blip became a
//! hard failure.

/// Full error text including every `source()`, e.g.
/// "error sending request for url (...): client error (Connect): dns error: ..."
pub fn error_chain(err: &(dyn std::error::Error + 'static)) -> String {
    let mut text = err.to_string();
    let mut current = err.source();
    while let Some(cause) = current {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        current = cause.source();
    }
    text
}

/// Prefix of the final error when a server's certificate is not accepted
pub const CERTIFICATE_ERROR: &str = "TLS_CERTIFICATE_ERROR";

/// A rejected certificate (expired, unknown issuer, wrong host): asking again cannot fix it
pub fn is_certificate_error_message(message: &str) -> bool {
    message.contains(CERTIFICATE_ERROR) || message.to_lowercase().contains("invalid peer certificate")
}

/// Whether an error message describes a temporary network problem worth waiting out
pub fn is_network_error_message(message: &str) -> bool {
    const NEEDLES: &[&str] = &[
        "error de red",
        "network error",
        "timedout",
        "timed out",
        "unreachable",
        "offline",
        "dns error",
        "failed to lookup address",
        "connection closed",
        "connection reset",
        "connection refused",
        "connection aborted",
        "hyper::error",
        "error sending request",
        "error decoding response body",
        "failed to read chunk",
        "broken pipe",
        "unexpected eof",
        // The server is overloaded or restarting: try again later, like a cut connection.
        // Exact statuses on purpose: "http 4xx" (404, 403...) are answers, not hiccups, and
        // "rate limit exceeded (429)" (CurseForge's "create an account" notice) is not matched.
        "http 408",
        "http 425",
        "http 429",
        "http 500",
        "http 502",
        "http 503",
        "http 504",
    ];
    if is_certificate_error_message(message) {
        return false;
    }
    let lower = message.to_lowercase();
    NEEDLES.iter().any(|needle| lower.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_real_reqwest_and_io_messages() {
        assert!(is_network_error_message("error sending request for url (https://edge.forgecdn.net/x.jar)"));
        assert!(is_network_error_message("Network error after 3 attempts: operation timed out"));
        assert!(is_network_error_message("Failed to read chunk: error decoding response body"));
        assert!(is_network_error_message("client error (Connect): dns error: failed to lookup address information"));
        assert!(is_network_error_message("An existing connection was forcibly closed (os error 10054): connection reset"));
    }

    #[test]
    fn overloaded_servers_count_as_temporary() {
        assert!(is_network_error_message("HTTP 503 Service Unavailable for https://piston-meta.mojang.com/x.json"));
        assert!(is_network_error_message("Failed to download the file after 4 attempts: HTTP 502 Bad Gateway"));
        assert!(is_network_error_message("CurseForge API error: HTTP 504 - Gateway Timeout"));
        assert!(is_network_error_message("HTTP 429 Too Many Requests for https://resources.download.minecraft.net/ab/abc"));
        assert!(is_network_error_message("HTTP 500 Internal Server Error for https://x/y"));
    }

    #[test]
    fn does_not_treat_real_failures_as_network_blips() {
        assert!(!is_network_error_message("HTTP 403 Forbidden for https://example.com/a.jar"));
        assert!(!is_network_error_message("Failed to download the file after 1 attempts: HTTP 404 Not Found"));
        assert!(!is_network_error_message("HTTP 401 Unauthorized"));
        assert!(!is_network_error_message("DISK_WRITE_ERROR: could not save mods/a.jar: access denied"));
        assert!(!is_network_error_message("Rate limit exceeded (429). Create a LuminaKraft account to increase your download limits."));
        assert!(!is_network_error_message("SHA1 mismatch for mods/a.jar"));
        assert!(!is_network_error_message("HTTP 404 Not Found for https://example.com/a.jar"));
        assert!(!is_network_error_message("No space left on device (os error 28)"));
        assert!(!is_network_error_message("Unsupported mod loader: rift"));
    }

    #[test]
    fn error_chain_includes_sources() {
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "error sending request")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let err = Outer(std::io::Error::new(std::io::ErrorKind::TimedOut, "operation timed out"));
        assert_eq!(error_chain(&err), "error sending request: operation timed out");
    }
}
