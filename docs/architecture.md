# Architecture

Nathan is a native RC-style desktop transmitter for unloaded ESC/motor bench work. **Setup and Control are the only primary screens.** There is no mandatory diagnostic/evidence questionnaire.

## Ownership

- `desktop/src/App.svelte`: Setup, Control, explicit action confirmations, percentage input, status and collapsed advanced settings/diagnostics. UI slider changes are coalesced; STOP cancels unsent values. `SimpleAudio.svelte` is an optional local observer, never an authority to change motor output.
- `desktop/src-tauri`: typed IPC and OS integration. The webview has no shell/serial/filesystem powers. One-click installation uses the existing Rust job executor.
- `lab-host::transmitter`: normal manual control and safe settings persistence. Checks compatible protocol/chip/safety capabilities, authorization, state and operating limits. Percentages map over configured stop/neutral → maximum and are rejected outside limits without clipping. New conservative profiles restore without diagnostic review while remaining disabled.
- `lab-host::device`: one serial actor per transport, bounded command queue and frame decoder, priority STOP, bounded meaningful/verbose logs and heartbeat tied to a current UI lease. Real serial and simulation share the protocol. UI rendering never touches a serial handle.
- `esc-protocol`: versioned bounded NDJSON with request IDs, handshake, typed commands, capabilities, acknowledgement and commanded telemetry. Duplicate/out-of-order requests are rejected except safe idempotent STOP. UTF-8 receive compatibility and ASCII-safe output preserve existing firmware responses.
- `esc-core`: portable configuration, microsecond-to-duty conversion and final safety policy. The firmware remains authoritative for explicit arming/dwell/operator confirmation, operating ranges, configuration lockouts, watchdog, calibration and STOP/fault latches.
- `firmware`: original Xtensa ESP32, GPIO25 hardware LEDC, 50 Hz / 16 bits by default, ESP-IDF 5.3.3 and installed HAL/SVC/SYS versions. Bounded UART work and nonblocking output keep safety checks running. No Arduino, Wi-Fi or software PWM.

## Control lifecycle

A compatible handshake disables output and opens Control. Connected never means physically armed. Explicit Enable selects the acknowledged configuration and sends ARM at its stop/neutral or startup override. A separate operator-confirmed physical armed indication allows CONFIRM_ARMED after the firmware dwell. Percentages then send microsecond PWM commands. Zero keeps the stop/neutral pulse; Disable sends disarm plus signal OFF. Emergency STOP cancels pending work and latches. Explicit recovery leaves output disabled and restores neither throttle nor experiments.

Boot/reset/reconnect never restore active output. Saved configurations are append-only revisions scoped to controller identity and protocol. Live authority, extended-range grants and commands are not persisted. Simulation receives its full-span runtime grant only on explicit Enable; physical policy is unchanged. Old reviewed profiles and research records remain intact; explicit loads validate current controller compatibility and conservative limits.

## Installation and development

One workspace and committed lockfiles serve native macOS and target-specific Xtensa builds. `xtask` selects native Rust for host work and the installed ESP toolchain/libclang only for firmware. Installation is an exclusive typed job with subprocess timeout/cancellation, serial safe-close, ELF compatibility check and disabled reconnect. Build/clean never flash; deployment requires explicit operator confirmation and battery disconnection.

`NATHAN_DEV_SIMULATION=1 cargo xtask dev` starts the real Tauri shell with a temporary data store and simulator, blocks physical ports/reset/flashing and never reuses real saved settings. Browser tests use a separate feature-gated localhost simulator adapter with no hardware or shell endpoints. Compiling firmware is separate from physical testing.

## Optional observation and retained diagnostics

`esc-audio` implements portable WAV/DSP; `lab-host::acoustics` owns optional native CPAL capture. Explicit listening is bounded, local and nonblocking; stream loss is incomplete input. Audio records share host-observed command/device events, not a calibrated ESC clock. Acoustic candidates never confirm RPM, arming or safe rotation and never change throttle.

The previous research backend (`esc-diagnostics`, coordinator, milestone/evidence history) remains an optional compatibility facility. It is not a normal control prerequisite and has no authority to restore motion. The obsolete research acoustic component and normal experiment-designer interface have been removed. Useful logs and isolated loopback remain behind Advanced diagnostics. GPIO32 capture requires a physically isolated GPIO25 jumper and retains its separate lease/deadline and shared-MCU-clock limitations.

Physical calibration is separate from normal operation. No verified applicable WANGCL manufacturer procedure has been identified; the frontend and transmitter API refuse physical calibration. Explicit simulation practice exercises the existing firmware sequence without pretending to certify this ESC. See [documentation assessment and firmware audit](rc-controller.md).
