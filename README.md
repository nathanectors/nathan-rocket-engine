# Nathan Motor Controller

A Rust ESP32 throttle controller with a simple Tauri desktop transmitter. **Two screens: Setup and Controller.** Scoped to secured, unloaded electric motor/ESC bench testing—no propeller or driven load.

![Control screen](docs/screenshots/rc-control.png)

## Start

```sh
cargo xtask setup
cargo xtask dev
```

macOS needs native Rust, Node.js ≥22.12, npm and Xcode Command Line Tools. Firmware builds additionally need the ESP-RS Xtensa toolchain, espflash, ldproxy, CMake, Ninja and Python. `cargo xtask doctor` reports missing tools. `cargo xtask setup --install-tools` offers explicit installation of global tools; ordinary startup never updates dependencies or flashes hardware.

1. Connect ESP32 USB. In **Setup**, select the adapter and Connect. Disconnect ESC battery power before opening a connection that may reset the board.
2. Use **Build & Flash** only if firmware is missing/incompatible or you want to update it. The app builds, installs and reconnects disabled after explicit confirmation.
3. Compatible firmware opens **Control** automatically. Returning sessions restore conservative saved settings for the same controller; no questionnaire, capture firmware requirement or repeated flash.
4. Secure the unloaded motor, remove any propeller/load and keep the battery disconnect accessible. **Enable motor control** sends the configured arming pulse. Apply ESC power according to its applicable startup instructions. Confirm arming only after you recognise its physical armed indication; silence/time/USB connection are not proof.
5. Use the slider, percentage entry, presets or ± controls. **0%** keeps the stop/neutral pulse active. **Disable motor control** disables signal. **STOP** latches emergency stop; **Recover** explicitly returns to disabled and never resumes throttle.

A percentage is a **throttle command**, not RPM or measured power. Unidirectional control uses **0% = 1000 µs (stop), 1% = 1216 µs, 100% = 1252 µs**. Values between 1% and 100% interpolate across 1216–1252 µs, rounded to whole microseconds. Click anywhere on the slider or enter an exact integer percentage. The operator observed starting at 1216 µs on this unloaded setup; this is not a guaranteed threshold under other conditions. The **Enable motor control** confirmation explicitly grants the 1252 µs operating ceiling for this session while disarmed; no separate Setup action is needed. Reconnects never restore this grant automatically; firmware guards still reject unsupported commands without clipping.

## Settings, calibration and listening

Collapsed **Advanced setup** contains supported runtime parameters, acknowledged values, Apply, Save, Restore defaults and saved profiles. Apply/load require Disarmed and signal OFF. Saved settings never contain active output, arming approval or an extended-range grant. GPIO25 is the supported output; changing the displayed GPIO cannot claim unsupported routing.

Calibration is separate from normal startup and throttle. Research found no verified manufacturer timing procedure for this particular WANGCL unit. Physical calibration is therefore unavailable; a clearly labelled simulation practice remains available. No full-throttle sequence runs automatically. See [ESC documentation assessment and firmware audit](docs/rc-controller.md).

**Optional listening** in Control records local audio and device/throttle events. It shows concise acoustic candidates, never measured RPM. It cannot arm, raise throttle or clear STOP. **Advanced diagnostics** retains timing, meaningful logs, strict Errors only, full protocol history, export and optional isolated loopback testing. It is never a prerequisite for Control.

## Hardware

- Original ESP32 Xtensa development board; target `xtensa-esp32-espidf`.
- WANGCL 40A ESC, XT60, 5 V / 3 A BEC; HRB **6000 mAh** 11.1 V 50C 3S LiPo (latest operator specification).
- GPIO25 → ESC signal; ESP32 GND → ESC signal ground. ESP32 power comes from USB.
- Insulate BEC +5 V; never connect it to GPIO/3V3 or the USB-powered ESP32 supply. ESP32 GPIO is 3.3 V and not 5 V tolerant; ESC signal acceptance requires applicable documentation/measurement.

```text
Mac USB ─────────── ESP32 (USB powered)
                       GPIO25 ───── ESC signal
                       GND ──────── ESC ground
                                    ESC BEC +5 V: insulated
3S LiPo ── physical disconnect ──── ESC XT60 ─── three motor phases
```

Disconnect battery before changing wiring/flashing. Persistent twitching, heat or other unexpected behaviour means STOP and physical battery disconnect. Software STOP cannot independently remove motor power. Historical loopback results do not verify ESC input voltage, arming or rotation.

## Build and verify

```sh
cargo xtask test
cargo xtask build
cargo xtask firmware-build
# Explicit flash only, with ESC battery disconnected:
cargo xtask flash --port /dev/cu.usbserial-0001 --authorize-flash --battery-disconnected
# Start the actual native app without any hardware access or real saved settings:
NATHAN_DEV_SIMULATION=1 cargo xtask dev
```

`cargo xtask build` creates the existing Nathan Rocket Engine Laboratory macOS app bundle; its identifier and data location remain compatible with existing installations. Screenshots: [Setup](docs/screenshots/rc-setup.png), [Control](docs/screenshots/rc-control.png).

For flashing trouble, use a data-capable USB cable, close serial monitors, reselect the adapter and inspect installation logs. With battery disconnected, hold BOOT, tap EN, start flashing and release BOOT once connected. Do not run multiple apps against the same serial port. [Toolchain and wiring details](docs/bench-guide.md), [protocol](docs/protocol.md), [architecture](docs/architecture.md). Older research/bench documents describe historical experiments, not mandatory product workflow or verified ESC specifications.
