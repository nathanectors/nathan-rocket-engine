# Nathan Motor Controller development conventions

## Product and architecture

- Exactly two primary screens: Setup and Controller. Configure, research milestones and verification questionnaires are not navigation prerequisites. Advanced setup contains editable configuration and separate calibration. Advanced diagnostics contains useful optional loopback tools, timing and logs.
- Native Tauri v2 (`desktop/src-tauri`) with Svelte/TypeScript presentation and typed IPC. Device I/O, validation, orchestration and persistence belong in Rust (`lab-host`). Never add filesystem/shell capabilities to the webview.
- `lab-host::transmitter` owns manual RC control, percentage conversion, conservative profile persistence and protocol compatibility. Existing research modules remain optional; never make their evidence gates mandatory for normal transmitter control.
- `esc-core` owns configuration validation, pulse conversion, explicit arming, restricted ranges, watchdog and STOP. `esc-protocol` owns versioned bounded NDJSON shared by simulator and firmware. No Arduino or software PWM.
- Firmware remains original Xtensa ESP32 (`xtensa-esp32-espidf`), GPIO25 hardware LEDC, 50 Hz / 16 bits by default. GPIO25 is the only supported output; show unsupported changes honestly. Optional physical capture uses GPIO32 and never establishes ESC arming or rotation.
- Preserve saved profiles, one-command `cargo xtask dev`, one-click firmware installation, shared dependencies and lockfiles. No Wi-Fi, loaded motors or sophisticated simulated ESC models.

## Manual control and safety

- A compatible connected controller may immediately open Control, with output disabled. Connection, a command acknowledgement and elapsed dwell are never physical ESC arming evidence.
- Enable requires explicit operator authorization and a secured unloaded motor, no propeller/driven load, and accessible physical battery disconnect. It selects the acknowledged profile and begins its arming pulse. A separate explicit observed-arming confirmation is required before throttle; the firmware independently enforces dwell.
- Unidirectional percentages use 0% = 1000 µs stop and 1–100% = 1216–1252 µs, rounded to whole microseconds. Bidirectional percentages remain neutral → configured maximum. These are commands, never RPM, speed or measured power. Simulation exercises 0–100%. Physical requests outside firmware operating limits are rejected clearly, never clipped or mapped to a smaller range silently.
- Distinguish zero throttle (stop/neutral pulse), signal OFF, disabled control and latched emergency STOP. STOP has priority over queues, experiments, persistence and audio. Recovery is an explicit action and leaves Disarmed / signal OFF without restoring throttle. Do not clear a latch on navigation, reconnect, enable or slider use.
- Never auto-arm, start, calibrate or actuate real hardware during development. Tests must not open real serial, microphones, reset or flash attached devices. `NATHAN_DEV_SIMULATION=1 cargo xtask dev` uses a temporary simulator-only data store and blocks physical connection/installation. Normal application startup may safely reconnect only the remembered controller, as requested by the product.
- Configuration changes require Disarmed and signal OFF. Defaults are experimental hypotheses, not verified WANGCL specifications. Extended ranges and calibration require explicit independent authorization. Never automatically restore extended ranges, live commands, approvals, armed state or experiments.
- Saved settings are append-only revisions bound to stable controller identity and compatible protocol. A saved configuration is not a working/verified ESC profile. Preserve old files and evidence without promoting them to physical truth.
- Software STOP is not certified protection; independent emergency stopping means disconnecting the ESC battery. ESP32 is USB powered. Common ground is required; insulate ESC BEC +5 V and never feed it into ESP32 GPIO/3V3.

## Optional audio, calibration and diagnostics

- Microphone is an optional observer in Control. Start only on explicit Start listening, stop on hide/leave/exit, bound captures to 60 seconds, and mark dropped/overrun input incomplete. Microphone errors must not block manual control or trigger motor commands.
- Show concise Silence / Beeping / Irregular vibration / Possible continuous rotation / Unknown sound. Record observations with controller events. Sound never confirms arming, clears faults, qualifies a profile or automatically changes throttle. No automatic acoustic throttle search.
- Calibration is separate from power-on, arming, programming mode and normal throttle. Do not assume a universal maximum-to-minimum sequence. Physical calibration is unavailable unless applicable manufacturer instructions are verified; generic/third-party listings alone do not qualify it. Simulation practice is clearly labelled and separately selected.
- The optional isolated PWM test requires explicit ESC battery/signal disconnection and GPIO25-to-GPIO32 jumper confirmation; it owns a separate bounded output lease only while testing. Keep existing heartbeat/deadline, latch gates and shared-clock measurement limitations. Never fabricate practice measurements.
- Default logs show meaningful changes/errors, not successful heartbeat/unchanged telemetry noise. Keep bounded full protocol history under Advanced. Errors-only always filters actual error severity.

## Tooling and validation

- Read actual installed APIs and official documentation before changing HAL, serial or Tauri calls. Root Cargo.toml centralizes versions; inherit workspace dependencies. Preserve Cargo.lock/package-lock.json, use --locked and npm ci, and do not run cargo update at startup.
- ESP-IDF is fixed to v5.3.3. Derive libclang from the installed ESP Rust toolchain. Use native macOS Rust for host builds and ESP only for firmware; no global ESP target or arbitrary shell export scripts.
- `cargo xtask test` runs host Rust tests, formatting, strict Clippy, Svelte/TypeScript/accessibility checks, frontend formatting/unit tests and hardware-free browser flows.
- Check desktop Rust with native `cargo clippy -p nathan-laboratory --all-targets --locked -- -D warnings`, production with `cargo xtask build`, and actual Xtensa with `cargo xtask firmware-build` plus target Clippy.
- Browser automation uses the feature-gated simulator-only server on localhost. It must never acquire real-port/flash/shell endpoints. Capture the current Setup/Control screenshots under docs/screenshots. Validate control gates, rejection without clipping, STOP, safe restoration, compatibility and audio independence.
- Use rg first. Do not spawn sub-agents unless explicitly requested. Do not add tests that simply mirror low-impact presentation changes; add meaningful safety, protocol and lifecycle coverage.
