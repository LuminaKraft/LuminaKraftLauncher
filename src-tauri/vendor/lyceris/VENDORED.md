# Lyceris 1.1.3

Source distribution from crates.io. Upstream commit `bca3f30ac36728eecf1cc6847a959ea8e80353ad`. See the accompanying license.

Local changes disable the unused OAuth HTTP backend, use ZIP 9.9.0, verify Forge and NeoForge installers against official Maven digests, and validate paths when extracting verified installer contents. The upstream launch example compiles as a doctest without installing or starting Minecraft. Keep the local changes reviewable against the exact upstream source. Prefer an equivalent reviewed upstream release when available.

Run network-isolated fixtures from the launcher workspace with `cargo test --locked -p lyceris`. Tests use synthetic data and a loopback listener.
