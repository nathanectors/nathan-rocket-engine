# Nathan Rocket Engine Laboratory

A guided **Setup → Configure → Run** native Tauri v2 + Rust + Svelte application for an original Xtensa ESP32 and an unloaded brushless ESC. Firmware uses ESP-IDF HAL hardware LEDC on GPIO25. The desktop, simulator and firmware share the same versioned serial protocol and independent firmware safety rules. No Arduino or Wi-Fi.

## Quick start

1. Clone this repository and enter it.
2. Run `cargo xtask setup` once.
3. Run `cargo xtask dev`.
4. Connect the ESP32 to USB, leaving the ESC battery disconnected.
5. In **Setup**, select the detected controller and check its installed firmware. Unrelated ports stay under connection options.
6. Use **Build & Flash** in the same Setup screen if compatible firmware is missing. Explicitly confirm disconnected motor battery power.
7. Follow **Configure** to review requirements, apply conservative settings, record verification, and save a motor profile. Then open **Run** and explicitly enable control.

Try **Setup → No controller handy? Try practice mode** first. It exercises the real Rust protocol/state machine without opening hardware. On subsequent launches, the production app reconnects the previously selected available ESP32, checks its firmware and restores a compatible saved profile. Opening USB may reset the board. It never automatically flashes, arms or restores a motor command. Keep a battery disconnect accessible.

### One-time prerequisites

Use native macOS Rust from [rustup](https://rustup.rs), Node.js **24 LTS** (or supported 22.12+), npm, Xcode command-line tools, CMake, Ninja and Python. Setup reports missing prerequisites and remediation commands; it does not silently install global software or use sudo.

```sh
cargo xtask setup
cargo xtask doctor
```

If system packages are missing, review and run the suggested commands yourself, for example `xcode-select --install` or `brew install cmake ninja python`. To authorize installation of missing Cargo tools and the Xtensa toolchain, use:

```sh
cargo xtask setup --install-tools
# Read the explanation and type INSTALL to authorize those installations.
```

Setup is idempotent. It installs locked frontend dependencies locally, checks native Rust, ESP-RS, espup, espflash, ldproxy, Node/npm, SDK prerequisites, macOS development tools, and enumerates serial ports. Doctor explains desktop and firmware readiness separately. Global tool versions are selected compatibly; installed working tools are preserved. The ESP installer uses `esp-lab`; an existing functional `esp` toolchain also works.

You do **not** need to source export-esp.sh. The task runner locates ESP libclang and selects the correct toolchain programmatically. It selects fully qualified native macOS Rust even if rustup's default host points to Rosetta/x86. The ESP-IDF build downloads SDK v5.3.3, matching GCC and Python dependencies on its first use. Allow several minutes and several GB of disk space.

## Developer commands

| Command | Behavior |
| --- | --- |
| `cargo xtask dev` | Check host prerequisites, prepare frontend dependencies, launch Tauri with hot reload; Ctrl-C terminates the development process group |
| `cargo xtask doctor` | Tool versions, missing prerequisites, separate build readiness and discovered ports; never opens devices |
| `cargo xtask setup [--install-tools]` | Idempotent local setup; explained confirmation before optional global installation |
| `cargo xtask test` | Host Rust tests, fmt, strict Clippy, strict Svelte/TypeScript/accessibility checks, Prettier and frontend tests |
| `cargo xtask build` | Build the native release `.app` bundle |
| `cargo xtask firmware-build` | Locked ESP32 release cross-build with automatic ESP environment |
| `cargo xtask flash --port /dev/cu.YOUR_DEVICE --authorize-flash --battery-disconnected` | Explicitly authorized CLI flash; do not run with ESC battery connected |
| `cargo xtask clean` | Remove generated Cargo build outputs; does not delete saved experiments/profiles or toolchains |

Artifacts: `target/xtensa-esp32-espidf/release/esc-lab` and `target/release/bundle/macos/Nathan Rocket Engine Laboratory.app`. Firmware build/flash/reset/cache operations remain available in the Rust backend and task runner. The native bundle is a local developer application, not a notarized public distribution; keep the source checkout and build tools available for firmware management.

Root Cargo.toml centralizes package metadata, dependency versions and lints. Stable crates use major requirements and pre-1.0 crates major.minor requirements. Cargo.lock and desktop/package-lock.json fix resolved versions; supported build commands use locked dependencies, and startup never performs cargo update. ESP crates remain on the proven compatible HAL 0.45 / SVC 0.51 / SYS 0.36 family, with embuild 0.33. **The exact ESP-IDF SDK v5.3.3 is intentional**: SDK versions are not Cargo dependency versions and changes need independent firmware validation. No patch-specific crate exceptions are currently required.

## Three-step workflow

**1. Setup** finds likely ESP32 adapters and automatically selects a single compatible adapter, filtering macOS port aliases. Connect over USB with motor battery disconnected. Check existing firmware, or use Build & Flash with explicit physical-safety confirmation. Progress uses plain English; compiler output and environment checks live under Setup troubleshooting. A successful compatible handshake enables Continue to Configure. A missing controller can be replaced by the clearly labeled practice simulator.

**2. Configure** is a compact two-column workspace: edit operating mode, frequency, stop/neutral, pulse limits, restricted test range, arming pulse/dwell, ramp parameters and heartbeat. Units and tooltips are beside the controls. Draft validation uses the shared firmware safety rules; Apply supported settings requires disabled output and does not arm. The WANGCL defaults are unverified hypotheses. In particular, 1000–1100 µs is a **software test restriction**, not a measured ESC operating range. Physical range extension is unavailable in this workspace; broader simulation ranges require an explicit simulation-only choice.

Saved, draft, acknowledged and verified settings are shown separately. Undo returns to acknowledged settings; Restore saved and Restore experimental defaults are also available. Save draft permits incomplete diagnostics. Save configuration qualifies Run only when the applicable prerequisites are satisfied. Use a different profile name or Save as new to create another profile; saving the same name appends a revision. The latest selection is remembered.

Contextual diagnostics cover signal timing/voltage, stop/neutral and actual arming response. Select a motor observation (nothing, beeps, twitching, smooth rotation, unexpected stop or other), record notes/reference and the result, then Record diagnostic result. These are explicit operator attestations, not measurements by the app. Twitching prompts checks of wiring, power, arming and commutation rather than an automatic throttle increase. Inspect command, acknowledgement & evidence separates sent PWM from physical observations. Signal, stop and arming records retain date, settings and controller/firmware binding. Changing arming dwell invalidates arming evidence while preserving signal and stop evidence; frequency changes invalidate all three. No sweeps or operating-limit discovery run automatically.

Profiles persist model, settings, observations, diagnostic records, modified/validated dates and controller/firmware/protocol binding. On restart, a matching factory controller identity, firmware version/build/git, protocol and configuration allow safe conservative settings restoration and direct navigation to Run. Incomplete, changed or incompatible profiles route to Configure with a reason. Firmware without stable identity requires manual verification; no automatic flashing occurs. The controller identity does not identify a replaced ESC or motor: reverify after bench hardware changes, and confirm the same bench before Enable. Simulation evidence never qualifies physical hardware. Advanced options contain profile files and existing unloaded diagnostic procedures, not ordinary configuration fields.

**3. Run** shows a large commanded percentage, a slider, an explicit Enable/Disable control, and STOP. The percentage covers only the reviewed forward test range from configured stop to restricted maximum; it is **not actual speed or full ESC throttle**. Enable starts the existing firmware arming sequence. Confirm observed arming separately after the required dwell; elapsed time alone never arms it. Every command remains subject to the firmware watchdog, ranges, faults and confirmation rules. The active profile and Edit configuration shortcut are prominent. PWM details are collapsed. No RPM/current/temperature/voltage appears without sensors.

**STOP is persistent**, including in confirmation dialogs; Escape also requests STOP. Hiding the interface requests STOP. A stop command never proves that physical rotation has ceased. Independent motor power removal requires the physical battery disconnect.

**Diagnostics** is a collapsed panel shared by the three steps. It holds internal state names, technical console, logs, filtering, copying and JSON/CSV export. No raw JSON or serialized experiment definition appears in the normal flow. Live histories remain bounded (400 device entries / 2000 build lines). No sensor readings are invented.

## UI tests and screenshots

`cargo xtask test` runs existing host tests, strict formatting/Clippy, Svelte/TypeScript/accessibility checks, unit tests and Playwright browser tests. The browser runtime is installed automatically on the first test run; this needs network access once, but adds no startup command to `cargo xtask dev`.

Browser tests drive the **actual Rust simulator** through a loopback-only, feature-gated adapter. That adapter has no physical serial, flashing or subprocess endpoint and is not part of the production desktop build. They cover all three steps, profile saving/reuse, prerequisite gating, setting invalidation, command/arming/STOP, firmware mismatch, USB selection metadata and the battery-disconnect approval gate. Physical device metadata in one discovery test is synthetic; no device is opened.

Screenshots regenerated by the browser suite: [Setup](docs/screenshots/01-setup-dark.png), [Configure](docs/screenshots/02-configure-dark.png), [Run](docs/screenshots/03-run-dark.png), [light theme](docs/screenshots/04-run-light.png), [returning-user Run](docs/screenshots/05-returning-run-dark.png). These use practice data and are not physical hardware verification.

## Hardware and first power-on

**Secure the motor, remove all propellers and driven loads, and keep a physical battery disconnect accessible.** Software STOP is not certified safety protection. Disconnecting USB does not disconnect the ESC battery. Physically disconnect battery power to independently remove motor power.

```text
Mac USB ─────────────────── ESP32 USB (independent power)
ESP32 GPIO25 ────────────── ESC signal
ESP32 GND ──────────────── ESC ground / battery negative
ESC red BEC +5 V ───────── insulated, DISCONNECTED from ESP32
Battery ─ disconnect ─ XT60 ─ ESC
ESC three phase leads ──── secured brushless motor, no propeller/load
```

Use printed GPIO labels, not assumed header positions on 30-pin board variants. ESP32 GPIO is **3.3 V and not 5 V tolerant**. The ESC's 5 V/3 A BEC rating says nothing about its signal threshold. Do not assume it recognizes 3.3 V PWM. If testing shows a suitable buffer is required, verify the ESC input threshold, then use a **unidirectional** non-inverting buffer that accepts 3.3 V input at its selected supply and provides the verified output voltage. A 5 V [AHCT-family buffer](https://www.ti.com/product/SN74AHCT125) can be appropriate after checking the exact part's datasheet, supply/decoupling, enable state and output voltage. Share ground, keep its output directed only toward ESC signal, and never feed 5 V back into ESP32. Do not connect BEC +5 V to GPIO, 3V3, or a USB-powered board's power rail. Consider an external ~10 kΩ signal pull-down and verify reset behavior with an analyser.

The WANGCL label does **not** verify the protocol, voltage threshold, stop, neutral, reverse support, tone patterns or calibration sequence. Initial **1000 µs unidirectional stop**, **1500 µs bidirectional neutral**, **2000 µs nominal maximum** and **50 Hz** are hypotheses. The initial permitted range is only 1000–1100 µs (or 1450–1550 µs bidirectional), and even these can cause abrupt movement. No automatic unknown-range sweep exists.

Start USB-only with battery disconnected. Confirm signal OFF and zero duty; verify ARM waveform without motor power first. Maintain heartbeat. For a physical startup trial, follow a guided procedure, change one hypothesis at a time, record tones, and confirm observed arming explicitly. Dwell never proves the physical ESC is armed. Calibration is optional, separately authorized, and may cause full-speed motion or enter programming mode: configured MAX 3 seconds, MIN 3 seconds, then disarm, with watchdog enforcement throughout. Do not use this generic timing if independent instructions for the actual ESC require something different.

See [bench guide](docs/bench-guide.md) for full first-power-on experiments and legacy console examples.

## Troubleshooting

| Problem | Checks |
| --- | --- |
| Missing Xtensa / libclang | `cargo xtask doctor`; `cargo xtask setup --install-tools`; update old espup if LLVM installation fails. Do not delete unrelated toolchains. No export script needs sourcing. |
| Node/native-module mismatch | Use one native Node 24 installation for npm and dev. Setup fingerprints lockfile and Node architecture and runs npm ci when needed. Avoid mixing Rosetta and ARM modules. |
| macOS SDK missing | Install Xcode command-line tools with xcode-select. Confirm native Rust and SDK architecture in doctor. |
| No USB serial port | Data-capable USB cable, direct USB port, actual bridge identification before vendor driver installation. CP210x/CH340 are common but not guaranteed. Enumeration does not open a device. |
| Serial port busy | Disconnect desktop before using another monitor; close other monitors before connecting/flashing. |
| Bootloader / flashing timeout | Battery disconnected: hold BOOT/GPIO0, tap EN, start authorized flashing, release BOOT when connecting. Check original ESP32 module; wrong-chip firmware is incompatible. |
| Build failure | Read compiler logs; verify cmake/ninja/python/ldproxy with doctor. First SDK preparation requires network/disk space. Native desktop and Xtensa firmware compile separately. |
| Reconnect failure | Board boot/reset or USB naming may change the port. Re-select it and handshake. Never resume throttle automatically. Version mismatch leaves output disabled. |
| Unexpected tones/motion | STOP and physically disconnect battery. Check common ground, supply, signal polarity, measured timing/voltage, and ESC protocol evidence. Do not increase throttle to silence unknown beeps. |

Verify GPIO25 with a 3.3 V-compatible logic analyser, common ground, >=10 MHz sampling and battery disconnected first. At 50 Hz the period is approximately **20,000 µs**; 16-bit tick ≈0.30518 µs. Conversion rounds `pulse_us × frequency_hz × 65536 / 1,000,000`: 1000 µs → 3277 counts, 1500 → 4915, 2000 → 6554. Inspect period, high time, polarity and jitter across boot, ARM, ramp, STOP, timeout, signal OFF and reset. Frequency and duty in the UI are commands/calculations, not analyser measurements.

## Architecture and validation

`esc-core` → portable safety/configuration; `esc-protocol` → shared NDJSON session; `firmware` → hardware integration; `lab-host` → serial actor, simulator, jobs, persistence and experiment runner; `desktop` → native UI; `xtask` → development lifecycle. See [architecture decisions](docs/architecture.md), [protocol](docs/protocol.md), [validation record](docs/validation.md), and [AGENTS.md](AGENTS.md).

Host tests run without ESP32 hardware. They cover conversion/overflow, configuration, arming, ramps, STOP, watchdog, protocol compatibility/serialization, serial failure, reconnect, simulator integration, experiment validation/cancellation, append-only storage and subprocess handling. Frontend tests cover commanded waveform geometry, plots, filtering and timestamps. Desktop Rust and firmware cross-compilation are checked separately. The simulator deliberately does not model ESC electronics, tones or physical motion.

Hardware acceptance remains operator work: actual GPIO boot/reset voltage and timing, ESC 3.3 V recognition, waveform jitter, physical arming, calibration, signal-loss behavior, USB reset/flash/reconnect on this particular board, and real motor stopping. No physical device was opened, reset, flashed or driven during implementation.

## Listen and Smart Configure

Configure now separates startup/safety settings from live Run commands, shows ESP32-reported values beside each draft, and warns when restricted endpoints are identical. **Restore Defaults** changes only the draft. The contextual twitching guide and commanded-PWM diagnostics help inspect the problem without raising throttle.

**Listen to your ESC** captures microphone audio locally only after Start listening. Rust detects tonal sequences and shows their waveform, durations, frequencies, gaps and a common device-event timeline. Save/compare labelled WAV recordings and export a local WAV + JSON bundle. Tones do not establish WANGCL meanings or successful arming. Optional HRB 3S battery metadata records label specifications, not measured health/voltage/current.

**Smart Configure** ranks read-only investigations, records supporting/contradicting evidence and remembers scoped results. Recommendations enter an editable draft; nothing is automatically applied or armed. Fully automatic diagnosis is available only for synthetic scenarios in simulation. Screenshots: [Configure with diagnostics](docs/screenshots/06-smart-configure-dark.png), [focused Smart Configure assistant](docs/screenshots/07-smart-assistant-dark.png). See [acoustic diagnostics and Smart Configure](docs/acoustic-diagnostics.md) for operation, architecture and remaining physical acceptance checks.
