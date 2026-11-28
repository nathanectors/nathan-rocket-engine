# Validation — 2026-11-28

Implemented and validated on an Apple Silicon Mac. Native host Rust is selected as `stable-aarch64-apple-darwin` (1.96.0); firmware uses `esp-lab` (Xtensa 1.97.0-nightly), ESP-IDF v5.3.3, HAL 0.45.2, SVC 0.51.0 and SYS 0.36.1. Frontend tools: Node 24.18.0 / npm 12, Tauri v2, Svelte 5 and Vite 8, resolved in the lockfiles.

## Automated evidence

- `cargo xtask test`: **42 Rust tests and 4 frontend tests passed**, Cargo formatting, host Clippy with warnings denied, Svelte/TypeScript/accessibility checks with warnings denied, and Prettier checks.
- Desktop Rust: `cargo clippy -p nathan-laboratory --all-targets --locked -- -D warnings` passed.
- `cargo xtask firmware-build`: actual original-ESP32 release ELF cross-build passed without manually sourcing environment exports.
- Firmware target Clippy passed with warnings denied using `xtensa-esp32-espidf` and the installed ESP compiler/libclang environment.
- `cargo xtask build`: native ARM64 macOS `.app` bundle generated successfully; embedded release frontend assets enabled.
- `cargo xtask dev`: frontend server, native Tauri compilation and application process launch succeeded; Ctrl-C cancelled the development process group.
- `cargo xtask setup` repeated successfully; the second invocation reused the locked frontend installation and did not install global tools or run npm ci again.
- npm dependency audit reported zero vulnerabilities for the committed dependency resolution at implementation time.

Host coverage includes conversion, overflow and numeric/configuration validation, physical-confirmation requirements, restricted ranges, ramp completion/cancellation, firmware heartbeat timeout, neutral behavior, simulated startup, JSON serialization and bounded framing, request/version compatibility, fault-latch preservation, disconnection/reconnection, simulator/watchdog integration, experiment validation and terminal STOP, append-only observations/profiles, typed build/flash arguments, image compatibility, job exclusivity, cancellation and subprocess errors. Serial failure tests use a nonexistent device path; image tests use synthetic ELF fixtures and never invoke a flasher.

## Not hardware validation

No existing physical serial device was opened, reset, flashed or driven. Port enumeration reads metadata only. Motor experiments in automated tests use the simulator and never constitute observations of a WANGCL ESC.

The operator still needs to verify actual board boot/reset output, 50 Hz / 16-bit GPIO25 timing and jitter, signal voltage/ESC input compatibility, power and signal startup order, real arming tones, neutral/reverse support, calibration protocol, USB bootloader/reset/flash/reconnect behavior and physical motor stopping. Keep motor mechanics unloaded and secured, BEC +5 V insulated, and an independent battery disconnect accessible.

The `.app` is a local developer build, not a notarized public release. Firmware management requires the source checkout and host/ESP development tools. GUI launch is a smoke check; the physical firmware deployment workflow remains unexecuted until explicitly authorized with battery power disconnected.
