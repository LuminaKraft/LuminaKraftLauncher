# Lyceris 1.1.3

Source distribution from crates.io. Upstream commit `bca3f30ac36728eecf1cc6847a959ea8e80353ad`. See the accompanying license.

Local changes disable the unused OAuth HTTP backend, use ZIP 9.9.0, verify Forge and NeoForge installers against official Maven digests, and validate paths when extracting verified installer contents. The upstream launch example compiles as a doctest without installing or starting Minecraft. Keep the local changes reviewable against the exact upstream source. Prefer an equivalent reviewed upstream release when available.

Run network-isolated fixtures from the launcher workspace with `cargo test --locked -p lyceris`. Tests use synthetic data and a loopback listener.

## Microsoft sign-in (0.1.15) — `src/auth/microsoft.rs`, `src/error.rs`
Original behaviour: the sign-in chain never looked at HTTP status; empty tokens and a
profile without id or name were returned as a successful account.

- Every step checks the status; a failed reply is never parsed as data.
- New errors `AuthRevoked` (invalid_grant and similar) and `AuthUnavailable` (408, 429, 5xx,
  unreadable or incomplete reply).
- Empty access token, refresh token, Minecraft token, profile id or name are rejected.
- `get_profile` uses the caller's client (it built its own, without timeouts).
- `MalformedToken` no longer contains the token. Error messages never include response bodies.
- Test-only `endpoint()` override, so the chain can run against a local fake server.

Request URLs, bodies and the public API are unchanged.
