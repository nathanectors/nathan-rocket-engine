# Isolated ESP32 PWM loopback self-test

The optional **Advanced · isolated PWM loopback** section in Configure contains **Test PWM Signal**. The test measures GPIO25 through a physical jumper into GPIO32 using a separate MCPWM hardware capture channel. It is not LEDC register readback, an audio estimate or a simulated ESC response.

**Do not run this with an ESC connected. Disconnect BOTH the ESC signal lead from GPIO25 and the ESC battery. Keep the BEC +5 V lead insulated. The ESP32 remains USB-powered.** Full-range electrical test pulses are authorized only for the isolated loopback, not for motor operation.

## Wiring and operation

```text
Mac USB ───────────── ESP32 power / serial

ESP32 GPIO25 OUT ─── jumper ─── ESP32 GPIO32 IN
                                  │
                           optional 10 kΩ
                                  │
                              ESP32 GND

ESC signal lead: disconnected from ESP32
ESC battery:    physically disconnected
ESC BEC +5 V:   insulated; never connected to ESP32 3.3 V
```

Verify GPIO32 is actually exposed and correctly labelled on your particular 30-pin board. The SoC/firmware supports it; software cannot identify a board's physical header wiring. GPIO32 is used only as an input with internal pulls disabled. The optional external pulldown prevents an unwired input floating. Do not guess a neighbouring header pin or feed 5 V into GPIO32.

1. Install the updated laboratory firmware through Setup using the existing one-click build/install flow, with battery disconnected and explicit flash approval.
2. If STOP/fault is latched, inspect the bench and use the existing explicit recovery to **Disarmed / signal OFF**. The self-test does not clear a latch.
3. Disconnect the ESC signal and battery, wire GPIO25 directly to GPIO32, and open Configure → **Test PWM Signal**.
4. Confirm the combined isolation and board/jumper conditions in the approval dialog. The fixed sweep then runs automatically, without per-point forms.
5. Inspect pass/fail/inconclusive and the concise latest capture. Expand measured results for individual values. Keep the ESC disconnected until completion and output OFF. A failed/inconclusive test does not establish the firmware as the cause: first check the physical jumper, pin labels and capture errors.
6. A fresh separate approval is required for any subsequent ESC experiment. Loopback success does not arm, qualify Run, establish ESC voltage compatibility or prove motor operation.

No self-test starts from boot, reconnect, profile restoration or ordinary investigation planning. Practice mode deliberately cannot return physical capture results.

## What runs

Fifteen fixed points exercise 40, 50, 100 and 400 Hz at 999–2000 µs, including adjacent 999/1000/1001 µs requests at 50 Hz and a final return from 400 Hz to 50 Hz. They use the existing GPIO25 LEDC timer/channel and 16-bit conversion. Normal ESC configuration and restricted ranges are not widened or replaced. Pending work is cancelled only after the already-disarmed / signal-OFF isolation authorization succeeds; a latched fault/STOP cannot pass that gate.

Each point has an off interval, 100 ms reconfiguration warmup, a 500 ms capture window and a settling interval followed by a quiet-LOW check. All waveform timing comes from hardware capture timestamps, not callback scheduling. A no-input point ends the sweep early as unsuccessful/inconclusive so the operator can fix wiring. The normal complete sequence takes about 12 seconds. A one-second command-heartbeat timeout and a 20-second firmware hard deadline stop isolated output independently of the desktop.

STOP/disarm/signal-OFF/handshake, protocol errors, faults or communications loss cancel the lease. Normal mode/frequency/arming/throttle/calibration commands are rejected while it owns output. Cancellation disables output and restores the prior timer frequency; it never restores an active signal or prior motor command. Explicit STOP remains latched. The receiver interrupt is disabled outside the isolated test, preventing a floating GPIO32 causing an interrupt storm.

## Measurements and comparison

The shared protocol returns captured values in indexed result records:

- Mean high time, low time, period, frequency and duty ratio.
- Minimum/maximum high time and peak-to-peak high/period jitter.
- Difference from the requested quantized 16-bit duty count.
- Complete sample count, estimated missing pulses, detected long-gap interruptions, invalid edge sequences and capture-queue drops.
- Unexpected edges or a HIGH input during steady disabled intervals.

The analysis handles 32-bit capture-counter wraparound. Missing counts use observed period gaps plus a window-count estimate with a two-cycle boundary allowance; no finite capture can certify events outside its window. Insufficient complete pulses and dropped capture input never pass. Quiet LOW is checked with the GPIO input level as well as the edge stream; a constant HIGH is not mistaken for successful disabling.

The frequency/period comparison allows 0.25% timer-frequency error, high duration 1 µs, high jitter 1 µs p-p and period jitter 2 µs p-p. Duty-count tolerance is the larger of 0.35 LEDC counts and four capture-clock ticks expressed as LEDC counts, accounting for input sampling/edge quantization. Adjacent 50 Hz vectors catch truncation/rounding mistakes; higher frequencies retain appropriate capture uncertainty. Failing a tolerance means the requested electrical test was not established, not automatic identification of a defective component.

Results are paginated over bounded NDJSON frames rather than placing the entire sweep in every heartbeat. UART parsing and safety-loop work stay bounded and nonblocking. After all completed records arrive, the desktop stores an immutable local report under the application data directory's `pwm-tests/`, with controller/firmware identity, progress, measured records and limitations. Reports are included in diagnostic exports. A retest cannot discard measurement records still being retrieved.

Only a complete passing native run with matching current frequency/stop point supplies automatic timing evidence to the investigation. Simulation, incomplete runs, capture errors, different settings and contradictory case records do not. This replaces manual timing attestation for values that were actually captured; it does not verify ESC input voltage, the physical meaning of a stop pulse, arming or rotation. Profile/Run physical prerequisites remain separate.

## Measurement limits

MCPWM timestamps GPIO32 edges through a separate input path, so it exercises output routing, LEDC reconfiguration, conversion, enable/disable and the jumper/input path. **It shares the ESP32 clock system with LEDC.** This is not an independently calibrated oscillator, oscilloscope voltage measurement or verification at the ESC connector. Common clock calibration errors, voltage thresholds, loading and ESC acceptance still require appropriate external measurement/documentation. A loopback PASS narrows PWM-generation timing hypotheses under tested conditions; it does not prove the undocumented ESC will operate correctly.

## API and driver audit

The installed HAL is `esp-idf-hal 0.45.2`, SDK ESP-IDF **5.3.3**. The HAL's installed RMT receiver is the legacy `RxRmtDriver` with idle-threshold/ringbuffer handling. MCPWM capture was selected as the appropriate alternative hardware peripheral: it timestamps both edges of a continuous PWM stream without treating a long low level as the end of a packet. No software bit-banging or ISR arrival timestamps are used.

The Rust implementation calls the SDK's `mcpwm_new_capture_timer`, `mcpwm_new_capture_channel`, capture callback registration, timer resolution getter and channel/timer lifecycle functions. GPIO32 is explicitly selected, both edges enabled, prescale 1, internal pulls and internal GPIO loopback disabled. The hardware resolution is retrieved from the SDK rather than assumed. The ISR only publishes timestamps/levels into a bounded atomic single-producer/single-consumer queue; it does not allocate, lock, log or block.

LEDC remains low-speed TIMER0 / CHANNEL0 on GPIO25, 16-bit resolution. The installed HAL configures `AUTO_CLK`; its SDK frequency setter is used without changing resolution. At these frequencies the configuration is valid on the original ESP32; actual output timing is verified by capture rather than trusted from getters. The conversion uses 65,536 period ticks and nearest rounding. `LedcDriver::get_duty()` is cached, so SDK `ledc_get_duty` / `ledc_get_freq` remain separately labelled register readback. HAL disable updates zero duty (constant LOW), not high impedance. Normal watchdog and state-machine restrictions are preserved.

The audit also corrected the mixed legacy-command/JSON response path: it now reports a failed LEDC update as a hardware error and attaches actual SDK readback / isolated-output status instead of returning an apparently successful stale acknowledgement. Partial capture-driver initialization now cleans up SDK resources. No physical PWM defect is declared from compilation alone.

Primary references checked against installed source and bindings:

- [ESP-IDF 5.3.3 MCPWM capture documentation](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/mcpwm.html).
- [SDK 5.3.3 capture declarations](https://github.com/espressif/esp-idf/blob/v5.3.3/components/esp_driver_mcpwm/include/driver/mcpwm_cap.h).
- [SDK hardware-capture example](https://github.com/espressif/esp-idf/blob/v5.3.3/examples/peripherals/mcpwm/mcpwm_capture_hc_sr04/main/mcpwm_capture_hc_sr04.c).
- [ESP32 GPIO restrictions, including input-only GPIO34–39](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/gpio.html).

## Logs and acoustic interface

Routine successful heartbeat commands/ACKs and unchanged telemetry now live in a separate bounded verbose protocol history. Default history retains errors, warnings, control acknowledgements and meaningful state/self-test transitions. Heartbeat counts are aggregated into one connection-health indicator. **Errors only** filters actual error-level entries; enabling Advanced verbose protocol logging does not defeat that filter. A hundred successful heartbeats no longer push useful default history out of view. Driver `E (...)` / `W (...)` serial output is classified accordingly.

The primary Smart Configure hypothesis/result-entry forms have been removed. Electrical results show the tested point, actual measurement, verdict and next action. Detailed case tables, historical evidence, FFT settings and raw logs stay expandable. Audio uses concise categories and visual timelines, now including sustained tonal activity separately from possible continuous rotation; long tone-group descriptions are condensed. Acoustic confidence remains a heuristic and cannot qualify motor operation.

## Development verification versus bench evidence

Automated tests exercise quantization/rounding, wraparound, jitter, missing pulses/interruptions, no input, stuck-HIGH/disable checks, overflow/inconclusive results, authorization/capability/latch gates, frame bounds, scoped evidence, heartbeat aggregation, error filtering and the native UI's no-fabricated-practice-results behavior. Existing motor safety, profile restoration and Setup → Configure → Run tests remain in place. No simulated ESC model was expanded.

The actual Xtensa firmware image and native application are compiled and checked against installed APIs. Initial implementation was verified without hardware. After explicit operator authorization and confirmation of isolation, the GPIO32 firmware was flashed and three consecutive physical loopback sweeps passed. See the [physical bench report](bench-results/gpio32-2026-11-29/README.md) and captured records. No ESC/motor actuation or real audio capture was performed.

Validation completed: **99 Rust host tests, 14 frontend unit tests and 11 browser flows** passed. Host/desktop Clippy, Svelte/TypeScript/accessibility checks and formatting passed. Strict Clippy for the actual Xtensa target and `cargo xtask firmware-build` passed; `cargo xtask build` produced the native macOS application bundle. These checks are software/build evidence, not a physical loopback PASS.


## Capture result followed by rejected serial frames

A bench report exposed a wire-encoding bug: the no-complete-pulses result contained an en dash in `GPIO25–GPIO34`. Firmware serialized UTF-8 while the desktop accepted only ASCII. Subsequent acknowledgements carried the same result, were discarded, and triggered a misleading controller timeout.

The updated desktop accepts bounded valid UTF-8, so **this repair does not require reflashing the already-installed firmware**. Future firmware also escapes non-ASCII JSON characters. Rejected frames are counted, repetitive warnings are coalesced, and a timeout after rejected frames identifies framing rather than assuming a USB failure. Safety deadlines and STOP behavior are unchanged.

Quit the old desktop and launch the updated application, reconnect in Setup, and retry only with the ESC signal disconnected and ESC battery removed, using the GPIO25-to-GPIO32 jumper. The expected no-input outcome is an inconclusive capture result, not a disconnect. If no complete pulses are still reported, check the jumper and actual GPIO pin labels; this software fix alone does not establish why capture saw no pulses. No throttle increase is part of this recovery.

Regression coverage sends the exact no-pulses result through the real bounded serial decoder, tests older firmware's raw UTF-8 output, Unicode round trips, malformed input recovery, rejection accounting and the user-facing framing explanation. These are software tests, not physical PWM measurements.


## GPIO32 capture revision

The loopback input is now GPIO32 (often labelled G32 or IO32); GPIO25 remains the output. This change requires newly built firmware and desktop software. The capability is `isolated-pwm-capture-gpio32-v1`, so older GPIO34 firmware cannot accidentally authorize a GPIO32 test. No automatic pin detection is performed. GPIO34-era reports remain historical evidence and cannot qualify the new firmware session.

Setup now requires the current GPIO32 capture capability for physical controllers, rather than accepting the protocol version alone. Older GPIO34 firmware keeps Build & Flash available and shows an update-required message. Simulator setup remains available without claiming physical capture. Historical GPIO34 messages are not relabelled.

The connected-device update regression now covers both CP2102 macOS paths: automatic reconnection populates the actual device target, and the port selector remains editable while connected (locked only during an active operation). Firmware installation uses the existing safe-stop/serial-close path before flashing.
