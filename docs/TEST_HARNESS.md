# Launcher test harness

The harness runs synthetic fixtures with local Java/Minecraft markers, isolated instance directories and test-only HTTP clients. Its runtime code is compiled into libtest only. Prepare the checkout with the dependencies already resolved by the project. Runs use offline Cargo and the local Node toolchain.

| Command from the repository root | Coverage |
| --- | --- |
| `node scripts/test-harness.mjs quick` | Vitest and report parser checks |
| `node scripts/test-harness.mjs integration` | Directed fixture cases and full Rust suite |
| `node scripts/test-harness.mjs integration --case harness_disk_gate` | Disk threshold and cleanup |
| `node scripts/test-harness.mjs integration --case harness_repair` | Repair, shared storage, locks and errors |
| `node scripts/test-harness.mjs integration --case harness_imports` | Imports, delta, user data and injected write failures |
| `node scripts/test-harness.mjs integration --case harness_network_and_scope` | Missing test scope, redirects, retry statuses and egress refusal |
| `node scripts/test-harness.mjs all` | Quick and integration suites |
| `node scripts/test-harness.mjs e2e --platform windows` | Opt-in native WebView2 with actual metadata IPC and simulated operation results |
| `node scripts/test-harness.mjs quick --case packaging-rejects-harness` | Opt-in Windows packaging rejection and binary exclusion |

JSON and Markdown appear under the printed temporary directory. The report distinguishes native and mixed evidence, counts the standalone Rust results and notes overlap with the full Rust total. Exit status 1 means a failed or incomplete check. Exit status 2 means prerequisites for verification could not be established. Logs omit private paths and authentication fields. Check artifacts before sharing them.

Native cases require a disposable Windows environment with WebView2 and loopback as its only available network. The harness checks the network precondition and refuses to launch the WebView otherwise. It never uses an ordinary launcher profile. The packaging check uses temporary Cargo targets. Checks that need the installer toolchain also require the isolated Windows environment. The default `all` command excludes native E2E and packaging.

The WebView frontend fixture can also be type-checked without opening a native window using `npx --no-install tsc -p tests/harness/tsconfig.json --noEmit`.

Eight historical Rust checks stay opt-in. The two Modrinth E2E tests use the real launcher data directory, Temurin and preflight need external network, the JVM test can use existing Java runtimes, the real-log test can emit log data, the speed test is a manual benchmark, and the secure store test changes the system keychain. The runner never invokes these with a blanket `--ignored`. Native harness children have dedicated exact selectors and require their fixture.

Native Linux, macOS, OneDrive, Unicode/NTFS equivalence and updating via installer remain **UNVERIFIED**. Synthetic cases do not contact production services. The JSON `benchmark` field is reserved for future measurements.
