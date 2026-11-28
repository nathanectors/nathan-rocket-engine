# Nathan Rocket Engine Laboratory

A native **Tauri v2 + Rust + Svelte** engineering workstation for an original Xtensa ESP32 and an unloaded brushless ESC. Firmware uses ESP-IDF HAL hardware LEDC on GPIO25. The desktop, simulator and firmware share the same versioned serial protocol and independent firmware safety rules. No Arduino or Wi-Fi.

## Quick start

1. Clone this repository and enter it.
2. Run `cargo xtask setup` once.
3. Run `cargo xtask dev`.
4. Connect the ESP32 to USB, leaving the ESC battery disconnected.
5. Open **Devices**, select its serial port, review the physical-safety confirmation and connect.
6. Open **Firmware → Build & Flash** and explicitly authorize deployment with battery disconnected.
7. Configure and test the ESC using **Laboratory** and **Experiments**.

Try **Devices → Simulator → Connect & handshake** first. It exercises the real Rust protocol/state machine without opening hardware. Startup only enumerates ports; it never opens, resets, flashes or arms a physical device.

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

Artifacts: `target/xtensa-esp32-espidf/release/esc-lab` and `target/release/bundle/macos/Nathan Rocket Engine Laboratory.app`. The desktop firmware pane also provides target-specific cache cleaning. The native bundle is a local developer application, not a notarized public distribution; keep the source checkout and build tools available for firmware management.

Root Cargo.toml centralizes package metadata, dependency versions and lints. Stable crates use major requirements and pre-1.0 crates major.minor requirements. Cargo.lock and desktop/package-lock.json fix resolved versions; supported build commands use locked dependencies, and startup never performs cargo update. ESP crates remain on the proven compatible HAL 0.45 / SVC 0.51 / SYS 0.36 family, with embuild 0.33. **The exact ESP-IDF SDK v5.3.3 is intentional**: SDK versions are not Cargo dependency versions and changes need independent firmware validation. No patch-specific crate exceptions are currently required.

## Desktop workflow

- **Devices:** USB discovery, likely ESP32 UART bridges, manual port entry, explicit connect/disconnect, baud rate, chip identity from firmware, build timestamp, version, Git commit, protocol and capabilities. Connection failures are visible; reopening requires a fresh handshake. Simulator error/mismatch devices are available for diagnostics.
- **Firmware:** Build only, Build & Flash, flash last successful build, choose a compatible local ELF, reset, clean and streamed compiler/flashing logs. Physical deployment requires authorization plus battery-disconnected confirmation. The backend requests STOP/disarm, closes serial, builds with the Xtensa compiler, validates the original-ESP32/protocol image marker, runs espflash, reconnects, checks protocol and expected firmware version, and verifies Disarmed/signal OFF. Only one firmware operation can own the device. Cancel kills its subprocess group. A failed reconnect never restores throttle.
- **Laboratory:** runtime mode, endpoints, neutral, frequency, arming pulse/dwell, restricted range, ramp duration/step and watchdog. GPIO25 is intentionally fixed and reported as the only supported pin. Apply is explicit and firmware requires Disarmed/signal OFF. Arming pulse blank means mode-specific stop; another arming hypothesis must remain inside the restricted range. Range extension requires explicit approval. Confirm physical arming separately after dwell. Commanded pulse, period, frequency, duty, signal, state, watchdog and ACK are displayed with a PWM waveform preview.
- **Experiments:** ten guided procedures for minimum/neutral startup, both power/signal orders, dwell, starting/running thresholds, acceleration, signal loss and calibration. Each shows objectives, preconditions, configuration, procedure and expected/unknown behavior. Preview the entire run and authorize movement first; physical arming/calibration still pause for separate confirmation. Record actual motion and beep patterns, then classify pass/fail/inconclusive.
- **Designer:** import/edit typed JSON, validate, save revisions, preview and execute bounded steps. Confirmations/observations pause execution. Waits are at most 60 seconds each, total waits at most ten minutes, ramps at most 60 seconds, and runs at most 15 minutes. STOP is terminal even if later steps exist. Firmware revalidates every command; an invalid/rejected step stops the run.
- **Profiles:** create, edit, duplicate, restore hypotheses, import/export, and load into the runtime editor. No profile is automatically sent to hardware. Verified/unverified evidence is separate; saving creates a new revision instead of overwriting earlier evidence.
- **Logs:** live structured command/response history, error filtering/search, copy, JSON/CSV export, build/flash output, timestamped experiments/state transitions, and plots for commanded pulse, frequency, duty and state. Live histories are bounded (400 device entries / 2000 build lines); export useful sessions before they roll over. JSON export includes saved experiment results and build output. No physical sensor values are invented.

STOP remains in the header and confirmation dialog; **Escape requests STOP**. Hiding the interface also requests STOP. Desktop heartbeat runs only with a recent UI polling lease; firmware independently disarms when accepted commands stop arriving. Automatic telemetry does not refresh the device watchdog. A background process, disconnected UI, software crash or autonomous PWM peripheral is not an independent emergency-stop mechanism.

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
