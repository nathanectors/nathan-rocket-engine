# Nathan Rocket Engine Laboratory conventions

## Architecture

- Native Tauri v2 desktop in `desktop/src-tauri`; Svelte/TypeScript is presentation and typed IPC only. Keep device I/O, validation, orchestration, experiments, and persistence in Rust (`lab-host`). Do not add shell/FS permissions to the webview.
- `esc-core` owns portable configuration, state transitions, restricted ranges, pulse conversion and watchdog rules. `esc-protocol` owns versioned NDJSON requests, acknowledgements, telemetry, capabilities and protocol-session handling. Both firmware and simulator use this implementation.
- `firmware` retains the `esc-lab` binary and original ESP32 `xtensa-esp32-espidf` target. GPIO25, hardware LEDC, 50 Hz / 16 bits by default. No Arduino or software PWM. GPIO reassignment is explicitly unsupported in this hardware build.
- `xtask` is the supported entry point: setup, doctor, dev, build, test, firmware-build, flash, clean. Select native macOS Rust explicitly and ESP Xtensa only for firmware. Never configure an ESP target globally.
- No Wi-Fi, remote dashboards or loaded-motor work in this phase. Preserve the legacy serial commands alongside the JSON protocol.

## Dependencies and tooling

- Root Cargo.toml is the single source for dependency versions, metadata and lint policy. Inherit using `.workspace = true`.
- Stable crates use major requirements, pre-1.0 crates use major.minor. Patch pinning needs a documented compatibility reason. Cargo.lock and desktop/package-lock.json belong in version control.
- Supported commands use `--locked` / `npm ci`; never run `cargo update` at startup. Test the installed crate APIs against source and official documentation before altering HAL, Tauri or serial calls.
- ESP-IDF SDK is intentionally fixed to v5.3.3 independently of Cargo version policy. `.cargo/config.toml` contains target-specific linker, time64, build-std and ESP-IDF metadata settings. Keep native host builds independent of Xtensa.
- Derive the ESP libclang path from the installed toolchain, never source arbitrary shell exports or require manual environment switching. Build/flash subprocesses use typed argument vectors, cancellation, bounded logs and timeouts.
- Setup may install local frontend dependencies. Global tool installation requires the explicit setup flag plus its explanatory confirmation. Never use sudo.

## Safety

- Never open a real serial port, reset/flash a board, or run physical motor experiments without explicit operator authorization. Enumeration, simulation, compiling and tests are allowed. Test missing-port failure paths using guaranteed nonexistent paths only.
- Boot/reset/flash/reconnect cannot start throttle or rearm. JSON sessions require a compatible handshake; mismatch disables output. Preserve fault/emergency latches. Require explicit profile selection, ARM, configured dwell and operator confirmation of observed physical arming.
- Firmware independently enforces restricted ranges, numeric bounds, configuration lockouts and heartbeat timeout. Time elapsed is never physical arming evidence. Defaults are hypotheses, not WANGCL specifications.
- STOP has priority over queued work and persistence. Cancel ramps, calibration and pending experiments; never execute later steps after a STOP step. Keep RX/TX, framing depth, queues and safety-loop work bounded. Avoid blocking SDK UART logs in the control loop.
- Configure only while Disarmed with signal off. Extended ranges and calibration require separate explicit confirmation. Never restore active output or verified ranges from storage automatically.
- Profiles/results are append-only revisions. Preserve verified and unverified observations separately. All simulation data is visibly labeled; telemetry is commanded, not physically measured.
- Software STOP is not certified safety protection. An accessible physical ESC battery disconnect is the independent means of removing motor power. BEC +5 V stays insulated; ESP32 remains USB-powered with common ground.

## Validation

- Run `cargo xtask test`: host Rust tests, formatting, Clippy with warnings denied, Svelte/TypeScript/accessibility checks, frontend formatting, and frontend tests. No attached hardware is required.
- Check desktop Rust separately with `cargo clippy -p nathan-laboratory --all-targets --locked -- -D warnings` and production integration with `cargo xtask build`.
- Run `cargo xtask firmware-build` for actual ESP32 compilation. Firmware-specific Clippy uses the same target/toolchain environment. Report compilation and simulation separately from bench validation.
- Add meaningful tests for changed safety behavior, framing/version compatibility, cancellation, command construction and serial failures. No tests may flash or open an existing physical serial device.
- Keep README quick-start simple. Record significant architecture decisions and unresolved physical acceptance checks under docs/.
