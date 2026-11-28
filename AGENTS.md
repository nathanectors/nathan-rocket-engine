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

- Development tools/tests must never open a real serial port, reset/flash a board, or run physical motor experiments without explicit operator authorization. The production app may reconnect only the previously selected available ESP32 on launch, as requested by the returning-user workflow; this authorizes safe handshake/configuration restoration only. Enumeration, simulation, compiling and tests are allowed. Test missing-port failure paths using guaranteed nonexistent paths only.
- Boot/reset/flash/reconnect cannot start throttle or rearm. JSON sessions require a compatible handshake; mismatch disables output. Preserve fault/emergency latches. Require explicit profile selection, ARM, configured dwell and operator confirmation of observed physical arming.
- Firmware independently enforces restricted ranges, numeric bounds, configuration lockouts and heartbeat timeout. Time elapsed is never physical arming evidence. Defaults are hypotheses, not WANGCL specifications.
- STOP has priority over queued work and persistence. Cancel ramps, calibration and pending experiments; never execute later steps after a STOP step. Keep RX/TX, framing depth, queues and safety-loop work bounded. Avoid blocking SDK UART logs in the control loop.
- Configure only while Disarmed with signal off. Extended ranges and calibration require separate explicit confirmation. Never restore active output or extended ranges from storage automatically. A compatible validated profile may restore conservative settings only while disarmed with signal off.
- Profiles/results are append-only revisions. Preserve verified and unverified observations separately. All simulation data is visibly labeled; telemetry is commanded, not physically measured.
- Software STOP is not certified safety protection. An accessible physical ESC battery disconnect is the independent means of removing motor power. BEC +5 V stays insulated; ESP32 remains USB-powered with common ground.

## Validation

- Run `cargo xtask test`: host Rust tests, formatting, Clippy with warnings denied, Svelte/TypeScript/accessibility checks, frontend formatting, and frontend tests. No attached hardware is required.
- Check desktop Rust separately with `cargo clippy -p nathan-laboratory --all-targets --locked -- -D warnings` and production integration with `cargo xtask build`.
- Run `cargo xtask firmware-build` for actual ESP32 compilation. Firmware-specific Clippy uses the same target/toolchain environment. Report compilation and simulation separately from bench validation.
- Add meaningful tests for changed safety behavior, framing/version compatibility, cancellation, command construction and serial failures. No tests may flash or open an existing physical serial device.
- Keep README quick-start simple. Record significant architecture decisions and unresolved physical acceptance checks under docs/.

## Beginner UX

- Exactly three primary steps: Setup, Configure, Run. No sidebar or parallel technical UI. Normal screens never display serialized objects or internal state-machine names; put them behind collapsed diagnostics.
- `lab-host::workflow` owns navigation/prerequisites, persistent configuration evidence and transient control approval, and the normal Run command gate. Never persist live approval or auto-enable from a loaded profile. Simulation evidence cannot verify physical hardware.
- Physical verification is an explicit operator attestation with references and observations, never an automatic discovery routine or a claim of instrument measurement. Controller/firmware changes invalidate applicable evidence; a restart alone does not. Track configuration dependencies per diagnostic and preserve unaffected evidence. Unknown device identity cannot qualify automatic profile restoration.
- Configure is one compact interactive workspace. Common parameters remain visible, validation uses shared firmware policies, and Save draft is separate from qualifying Save configuration. Observations never automatically raise commands or establish physical measurements.
- Persist profile selection, configuration, dated diagnostic records and controller/firmware binding; never persist an armed state, output, active command or pending experiment. Setup/Configure may be skipped only after a compatible handshake and applicable verification.
- Run percentages map only into the existing reviewed forward restricted range; they are not physical speed. Existing firmware and diagnostic backend APIs stay authoritative.
- UI automation uses the feature-gated `ux-simulator-server` on loopback. It must never grow a real-port, flash, shell or subprocess endpoint. Playwright captures screenshots under docs/screenshots; test output directories stay ignored.

## Acoustic and Smart Configure diagnostics

- `esc-audio` owns portable acoustic analysis/WAV/pattern comparisons; `esc-diagnostics` owns deterministic hypotheses, evidence, proposed investigations, scoped memory and simulation planning. Neither crate may own a transport or motor-command sender. Firmware must not depend on them.
- `lab-host::acoustics` captures through the optional desktop-only CPAL feature. No microphone starts on launch, enumeration, restore or navigation. Start listening is explicit; stop on hide/leave/exit. Keep callbacks bounded and nonblocking, analysis on a worker, capture at most 60 seconds, and mark dropped input incomplete. Never open a real microphone in automated tests.
- Audio is observational only. No automatic arming, configuration edits, throttle escalation, sweeps or profile verification from tones, silence or time. An unknown WANGCL pattern stays unknown; exact-model documentation or reliable operator verification with a reference is needed for a recorded meaning. Synthetic evidence cannot confirm physical meanings.
- Persist local WAV/JSON metadata and diagnostic session revisions. Use host monotonic/sample offsets for correlation; describe timestamps as host-observed, not calibrated ESC latency. Preserve archived evidence across scope changes without reusing it for a different controller/firmware/configuration/battery. Future measurement observations must identify source/unit and never fabricate disconnected sensor readings.
- Keep Smart Configure and listening inside Configure. Settings, effective startup pulse, acknowledged configuration, commanded PWM and measured acoustic features must remain distinct. Equal restricted endpoints deserve an explicit warning. Suggestions populate an editable draft only; physical Apply/Run prerequisites stay authoritative.
