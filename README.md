# Antigravity Mobile (100% Rust)

A standalone, zero-Gradle, zero-Kotlin Android autonomous coding IDE built entirely in Rust.

## Stack
- **UI & Android Host:** `eframe` + `egui` + `wgpu` (`gles`) via `android-native-activity` and `cargo-apk2`.
- **Networking & TLS:** `reqwest` with `rustls-tls` (no OpenSSL or `/etc/ssl` dependencies on Android Bionic).
- **Agent & Tools:** Native Rust async tool loop (`read_file`, `write_file`, `list_dir`, `search_files`, `run_command`) with Review vs. Turbo policies.
- **Wireless Debugging:** Pure-Rust mDNS discovery (`mdns-sd`) for `_adb-tls-connect._tcp.local.` and `_adb-tls-pairing._tcp.local.`.

## Quick Start from Termux
```bash
chmod +x bootstrap-termux.sh
./bootstrap-termux.sh antigravity-mobile-rs
```
