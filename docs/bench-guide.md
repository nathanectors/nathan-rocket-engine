# Hardware bench guide and legacy serial console

**Remove the propeller and disconnect the mechanical load. Secure the motor. Keep a physical battery disconnect within reach.** Software STOP, signal removal, USB disconnection, and an ESP32 reset are not independent emergency stops. The ESC may retain power or behave unexpectedly when its signal disappears. Physically disconnect its battery to independently remove motor power.

The WANGCL 40A label does not establish its signal protocol, endpoints, neutral, arming tones, reverse support, or calibration procedure. The defaults below are **configurable hypotheses**, not verified manufacturer specifications. No physical ESC behavior is inferred from a timer or from passing tests.

For installation, desktop use and the current workspace/build commands, see [README](../README.md). These procedures describe deliberate unloaded hardware trials; no WANGCL signal specification has been verified by software tests. The desktop uses shared JSON requests while the legacy text commands below remain supported.

## Wiring

Check the **printed GPIO label**, not the physical header position; 30-pin board layouts vary.

```text
Mac USB ─────────────────────── ESP32 USB (independent power)
ESP32 GPIO25 ────────────────── ESC signal (verify connector labeling)
ESP32 GND ───────────────────── ESC signal ground / battery negative
ESC red BEC +5V ─────────────── insulated, NOT connected to ESP32
Battery via disconnect ─ XT60 ─ ESC power input
ESC three motor phase leads ── brushless motor (secured, no propeller)
```

ESP32 GPIO is 3.3 V logic and is not 5 V tolerant. Never connect BEC +5 V to GPIO25, a 3V3 pin, or a USB-powered board's power rail. The ESC's 5 V/3 A BEC rating describes a power output, not its signal input voltage requirement. Verify whether this particular ESC recognizes 3.3 V PWM; if it does not, use an appropriate unidirectional logic buffer after checking its input requirements. Never feed a 5 V signal back into ESP32 GPIO. Confirm connector functions rather than trusting wire colors alone. Common ground is mandatory. Consider an external ~10 kΩ GPIO25-to-ground pull-down to keep the signal low while reset leaves the pin undriven; verify on the analyser.

## States and safety behavior

`Boot → Disarmed → Arming → Ready ↔ Running`. Calibration is a separate explicit path through `Calibrating`. `Fault` and `EmergencyStop` require explicit recovery. A fresh boot forgets profile selection, confirmations, and range extensions and keeps GPIO25 at zero duty.

- Select `SET MODE UNIDIRECTIONAL` or `SET MODE BIDIRECTIONAL` while disarmed and signal off. Default stop is MIN=1000 µs in unidirectional mode; default bidirectional stop is NEUTRAL=1500 µs. MAX=2000 µs. MIN < NEUTRAL < MAX is required even in unidirectional mode.
- `ARM` starts only the configured stop pulse and enters Arming. Wait at least 3 seconds and physically observe the ESC's response. **Only `CONFIRM_ARMED` enters Ready.** The firmware cannot determine whether the ESC really armed.
- Default restricted motion range is 1000–1100 µs unidirectional, or 1450–1550 µs bidirectional. Even these ranges can produce substantial motion; begin at stop and small increments.
- Every valid, accepted command refreshes the heartbeat; malformed/rejected commands do not. Default timeout is 3000 ms. Send `HEARTBEAT` at least once per second during active experiments. On expiry the firmware cancels work, applies the configured stop pulse, and disarms. Subsequent heartbeat commands do not rearm it.
- `STOP` immediately cancels ramps, calibration and proposed range extensions; applies the configured stop pulse if output was enabled; and latches EmergencyStop. Use `DISARM` explicitly before rearming. Hardware changes take effect at a PWM update boundary; physical deceleration depends on the ESC and motor.
- `DISARM` cancels work and commands stop, retaining the existing signal enabled/disabled setting. `SIGNAL OFF` cancels work, disarms, and drives zero duty (constant low), not high impedance. Some ESCs react poorly to signal loss. `SIGNAL ON` is accepted only after ARM; it cannot bypass arming.
- Frequency/mode/configuration edits require Disarmed **and SIGNAL OFF**. All profile edits restore conservative test limits and invalidate pending extensions. Settings are RAM-only. Frequency is limited to 40–400 Hz and must leave room for MAX within the period. Pulses are bounded to 500–2500 µs; ramp durations to 1–60000 ms; heartbeat timeout to 500–60000 ms.
- Hardware/UART failures enter Fault and attempt to disable output. A failed peripheral write cannot prove the output is safe: disconnect the battery. An unexpected process crash, power failure, or hung CPU can leave autonomous LEDC pulses running until reset; heartbeat enforcement requires a running CPU.

UART reads use zero timeout; output uses hardware FIFO nonblocking writes with a bounded 8192-byte report queue. Work per loop is bounded, with a nominal 5 ms safety interval plus processing/scheduling time. Saturation may drop reports (`dropped=` increases), but it does not block safety enforcement. Flooded or corrupted UART input is not a reliable emergency-stop channel. No hardware fade is used: ramps update the hardware duty each tick so STOP can cancel them.

## Commands and reports

| Command | Meaning |
| --- | --- |
| `HELP`, `STATUS` | List commands / current diagnostic snapshot |
| `ARM`, `CONFIRM_ARMED` | Start stop pulse / confirm observed arming after dwell |
| `DISARM`, `STOP` | Safe stop and disarm / latched emergency stop |
| `PWM <microseconds>` | Command a pulse within the confirmed restricted range |
| `RAMP <target_microseconds> <duration_ms>` | Nonblocking linear ramp within that range |
| `FREQ <frequency>` | Change PWM frequency while disarmed, signal off |
| `SET MIN <us>`, `SET MAX <us>`, `SET NEUTRAL <us>` | Edit experimental profile; restore restricted limits |
| `SET MODE UNIDIRECTIONAL`, `SET MODE BIDIRECTIONAL` | Explicitly select safe startup profile |
| `SIGNAL OFF`, `SIGNAL ON` | Disable/disarm / enable only during an arming session |
| `CALIBRATE`, `CONFIRM_CALIBRATION` | Request and separately authorize high/low calibration experiment |
| `HEARTBEAT` | Refresh communications watchdog |
| `SET HEARTBEAT <ms>` | Change watchdog timeout while disarmed, signal off |
| `SET TEST_RANGE <min_us> <max_us>`, `CONFIRM_RANGE` | Propose and explicitly accept a range extension |

Each command produces a timestamped snapshot; STATUS also appears once per second. Fields include monotonic milliseconds since startup, state, mode/profile selection, signal, configured endpoints and stop, test and proposed ranges, heartbeat timeout, PWM frequency, 16-bit duty counts/65536 and percentage, commanded pulse width, ramp flag, and dropped-report count. Pulse is the desired stop value even when signal is OFF; actual output duty is then zero. These are software diagnostics, not oscilloscope measurements or motor telemetry.

Example first arming session (maintain heartbeat while waiting):

```text
STATUS
SET MODE UNIDIRECTIONAL
ARM
HEARTBEAT
HEARTBEAT
# Wait >= 3 seconds since ARM, observe physical arming, continue heartbeats.
CONFIRM_ARMED
PWM 1010
HEARTBEAT
PWM 1000
RAMP 1050 1000
HEARTBEAT
STOP
DISARM
SIGNAL OFF
```

Lines beginning `#` above are instructions for the operator, not accepted console commands. For manual diagnostics a longer watchdog can be selected before ARM, e.g. `SET HEARTBEAT 10000`, but this also increases the interval before communications loss stops output. Restore a short timeout for actual tests. Never configure a background heartbeat sender that hides operator absence unintentionally.

Range extension, only after completing low-range tests and with battery disconnected:

```text
DISARM
SIGNAL OFF
SET TEST_RANGE 1000 1150
STATUS
CONFIRM_RANGE
ARM
```

A proposed range expires after 10 seconds; confirmation is single-use and requires disarmed/signal off. Confirming a range does not itself arm or change output. STOP, DISARM, ARM, SIGNAL OFF, profile edits and faults clear proposals. Start with incremental extensions, not full throttle.

## Safe first power-on and WANGCL arming experiments

1. Disconnect the ESC battery, remove propeller/load, secure the motor, verify polarity and the common ground. Leave the BEC positive lead insulated. Flash only after approval.
2. Boot on USB only. Verify Disarmed, `selected=false`, `signal=false`, and duty zero. Measure GPIO25 before connecting the ESC signal. Reset the board and verify it never emits startup throttle pulses.
3. Select `SET MODE UNIDIRECTIONAL`. With battery still disconnected, send ARM and measure the 1000 µs / 20 ms waveform. Send HEARTBEAT each second. Verify STOP, SIGNAL OFF and heartbeat loss on the analyser before adding battery power.
4. For the first ESC trial, disconnect battery, DISARM and SIGNAL OFF. Select the profile again if necessary, then ARM with the motor unloaded. Verify the low pulse, connect the battery within the heartbeat window, and record exact beep patterns/timing and current state. Keep heartbeat active. Do not send CONFIRM_ARMED unless you recognize physical arming; do not guess that silence means success.
5. If the ESC does not arm, STOP and physically disconnect the battery. Record pulse, frequency, signal voltage and tones. Check common ground, signal polarity, motor connection (many tones come from windings), battery health, and 3.3 V signal recognition. Do not increase throttle to silence unexplained beeps.
6. Compare a second controlled trial with battery connected while signal is OFF, followed by ARM. Change only this startup order. An ESC may require valid low pulses at power-up or only accept them after power-up; do not assume either. Disconnect battery between trials. Monitor for unexpected motion even at a hypothesized stop pulse.
7. Only after verified physical arming, send CONFIRM_ARMED and try PWM 1010, then PWM 1000. Increase in small steps within 1000–1100 µs, with heartbeat and the battery disconnect ready. If the motor starts abruptly, STOP and disconnect battery; revise the hypotheses before continuing.
8. Bidirectional mode is a separate experiment only if evidence supports that protocol. Disconnect power, DISARM, SIGNAL OFF, SET MODE BIDIRECTIONAL. Verify 1500 µs neutral without battery first. Test either side of neutral very cautiously; 1450 µs can command reverse. This setting does not program reverse capability into the ESC.

Keep a bench log of startup order, configured values, measured timing/voltage, beeps, battery voltage and observed motion. No routine automatically sweeps the throttle range.

## Optional calibration experiment

Calibration is **not required for the first low-pulse arming trials**. Obtain reliable instructions for this particular ESC before attempting it. The generic high-then-low experiment here is not a validated WANGCL procedure and may cause full-speed motion or enter a programming menu.

With battery disconnected, no propeller/load, confirmed wiring and a ready battery disconnect:

1. DISARM, SIGNAL OFF, select UNIDIRECTIONAL and verify MIN/MAX on the analyser without ESC battery power.
2. Keep heartbeat active. Send CALIBRATE. Output stays OFF; read the warning and verify the endpoints with STATUS.
3. Only if deliberately accepting this high-throttle experiment, send CONFIRM_CALIBRATION within 10 seconds (and maintain the heartbeat). It immediately outputs configured MAX for **3 seconds**, then MIN for **3 seconds**, then disarms at MIN. If the heartbeat is not maintained it stops sooner, including at the default 3-second boundary.
4. Battery connection timing must match the independently verified ESC instructions; this firmware cannot detect battery insertion or tones. If the required timing differs, do not use this routine. STOP cancels any stage immediately. Disconnect battery on unexpected behavior.
5. The routine never declares the ESC calibrated or armed. Power-cycle deliberately and repeat ordinary low-pulse arming with operator confirmation. Bidirectional calibration is rejected because its protocol is unknown.

## Verify timing with a logic analyser

With ESC battery disconnected, connect analyser ground to common ground and a 3.3 V-compatible digital input to GPIO25. Sample at >=10 MHz. Capture boot, ARM, PWM commands, ramp, STOP, SIGNAL OFF, heartbeat expiry and reset.

At 50 Hz the period should be approximately 20,000 µs. A 16-bit tick is 20,000/65536 ≈ 0.30518 µs. Conversion uses `round(pulse_us * frequency_hz * 65536 / 1_000_000)`: 1000 µs → 3277 counts (~1000.061 µs), 1500 → 4915 (~1499.939 µs), 2000 → 6554 (~2000.122 µs). Check high time, period, polarity and jitter across many frames; a percentage display alone is insufficient. Crystal/clock-divider rounding adds hardware timing error. Confirm changed frequencies with the analyser rather than trusting configuration output.

Verify constant low at boot and SIGNAL OFF. During ramps, PWM edges must remain hardware generated. Confirm STOP restores the stop pulse with no remaining ramp, and no subsequent commands cause motion until explicit recovery/arming. For timeout tests stop sending all accepted commands; STATUS itself refreshes the watchdog when requested by the operator (automatic periodic reports do not).

## USB/build troubleshooting

- Use a data USB cable and direct USB port. Close other serial monitors. Check `/dev/cu.*` before/after plugging in; identify the board's actual bridge (often CP210x or CH340) before installing vendor drivers.
- If connecting fails, disconnect ESC battery, hold BOOT (GPIO0), tap EN, start flashing, then release BOOT when connecting. Reduce flashing baud if the link is unreliable. Do not short unidentified pins.
- Select `--chip esp32`, never C3/S3; check original ESP32 module markings. Wrong-chip images are incompatible.
- If `ldproxy` is missing, install it and ensure Cargo's bin directory is on PATH. For libclang errors, source the correct espup export file and avoid mixing ARM and x86 libraries. Missing cmake/ninja/python errors need those host tools, not source-code API changes.
- SDK defaults live at workspace root. After SDK-default edits, a cached sdkconfig may take precedence; review generated config and remove only the relevant generated build config before rebuilding. Never remove toolchains or whole SDK installs to fix a project configuration issue.
- Repeated resets/brownouts indicate power, USB cable, interference, or grounding issues; disconnect motor power while diagnosing. Do not use the BEC to backfeed a USB-powered development board.

## API references

Implementation was checked against downloaded **0.45.2 HAL source**, its packaged `examples/ledc_simple.rs`, and UART `read(..., 0)` / `write_nb` implementations. HAL uses `LedcTimerDriver::new`, `TimerConfig::frequency/resolution`, `Resolution::Bits16`, `LedcDriver::new/set_duty/disable`, and `LedcTimerDriver::set_frequency`. Duty conversion uses 65536 period ticks, not the maximum duty value 65535.

- [Pinned HAL LEDC source](https://docs.rs/esp-idf-hal/0.45.2/src/esp_idf_hal/ledc.rs.html)
- [Pinned HAL UART source](https://docs.rs/esp-idf-hal/0.45.2/src/esp_idf_hal/uart.rs.html)
- [ESP-IDF 5.3.3 LEDC reference](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/ledc.html)
- [Official espup installation and environment setup](https://github.com/esp-rs/espup)
- [Official ESP-IDF Rust template](https://github.com/esp-rs/esp-idf-template)
