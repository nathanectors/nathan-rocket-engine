# Physical ESC investigation

Configure investigates an undocumented ESC; it does not identify WANGCL firmware from a simulation. Setup → Configure → Run, `cargo xtask dev`, saved profiles and firmware installation remain available. Manual configuration is collapsed. The motor must be unloaded, secured and disconnected from propellers. Keep an independent battery disconnect accessible. Insulate the ESC's BEC +5 V; the ESP32 stays USB-powered with common ground.

## Implementation audit and corrections

- Boot/disarm intentionally leaves PWM OFF. USB connection and configuration acknowledgement do not enable output. Configure explains OFF in terms of reported state instead of interpreting it as an ESC fault.
- GPIO25 is a typed HAL output. LEDC timer/channel 0 use **low-speed** mode on this HAL; SDK readback uses that same mode. Default 50 Hz/16 bits is supported by the original ESP32 configuration. `pulse_to_duty` uses 65,536 ticks and nearest rounding: 1,000 µs at 50 Hz is 3,277 ticks. Host tests cover rounding, supported frequencies and disabled output. No GPIO/timer/conversion defect was demonstrated.
- JSON command telemetry previously could precede the hardware apply, and watchdog changes could precede another apply. Responses and periodic telemetry are now refreshed after applying current state. SDK `ledc_get_freq` / `ledc_get_duty` register readback is included. HAL's cached duty is not presented as readback. Pin selection is configuration, not an electrical probe measurement.
- Acoustic detection formerly searched only through 8 kHz and used a high amplitude floor. Rejected tones could also contaminate its adaptive noise estimate. Analysis now searches a wider band, estimates noise spectrally and evaluates several bounded threshold profiles offline. Original analysis/settings remain in metadata; WAV content is unchanged.
- Multichannel audio formerly could cancel when channels had opposite polarity. Capture selects the strongest channel rather than averaging it to silence. Input format, channel count, sample count, peak, RMS, clipping, incomplete-input status and spectral evidence are recorded. Playback requires a separate explicit action. No microphone starts automatically.

A read-only audit of an existing local 60-second, mono 48 kHz PCM recording found 2,880,000 samples, 2,544,561 nonzero samples, peak about 0.158 and whole-recording RMS about 0.00375. Offline reanalysis recovered candidate events near 16 kHz, outside the old passband. These are acoustic candidates, not decoded WANGCL messages. The private WAV is not included in the repository. Reproduce on an authorized local capture with:

```sh
cargo run -p esc-audio --example inspect -- /path/to/capture.wav
```

## What is collected automatically

After an operator connects through Setup, the app collects the compatible handshake, controller identity when available, build/version, supported pin/resolution, acknowledged configuration, commanded pulse/state and optional SDK peripheral readback. Older firmware that lacks readback remains explicitly unverified. These fields are software observations, never independent electrical measurements.

Start investigation is observational. It evaluates firmware/peripheral consistency, explains signal OFF, scopes previous evidence, and reanalyses an eligible saved capture without opening a microphone or changing motor commands. Captures made during an investigation are preserved and analysed offline when listening ends. Unknown tones receive persistent fingerprint IDs; similar recordings reuse a catalog entry. Simulation entries are separate. A fingerprint records tone count, pitches, durations, intervals and repetition without assigning an error meaning.

Actual transport logs/ACKs, peripheral changes, faults and STOP are recorded even when the microphone is off. Operator battery markers and observations are timestamped. Acoustic events use capture epoch plus sample offset. External instruments retain their own clock; host receipt is not calibrated ESC response latency. Session comparison exposes differences in acknowledged configuration, supply metadata, controller/firmware and peripheral snapshots. Recording comparison exposes acoustic differences; neither implies causation. Export includes sessions, fingerprints, WAV/metadata and original instrument CSV imports.

## Approved physical proposals

The planner cannot send motor commands. The native executor offers a single fixed **50 Hz / 1,000 µs hypothesis**, using the existing validated configuration/ARM interface and conservative firmware limits. No frequency search, calibration, throttle escalation or automatic CONFIRM_ARMED occurs.

1. Disconnect ESC battery power. Explicitly approve a bounded GPIO25 signal test and capture at least three complete pulses with a logic analyser. An 8-second deadline requests priority STOP. The firmware watchdog is independent of the desktop deadline.
2. Import the waveform. Inspect voltage with an appropriate voltage-capable instrument; binary edge data does not establish 3.3 V compatibility.
3. Only after an independent waveform check and consistent readback may the operator separately approve a powered startup observation. The pulse remains an unverified ESC hypothesis and may cause movement. Record power connection and listen explicitly. Stop immediately for twitching, abnormal current, heat or any fault.
4. STOP/fault latches require explicit recovery. No pending diagnostic command automatically rearms. No developer test opens a real port, microphone, speaker or battery connection.

This deliberately limited executor cannot establish the complete operating range or safe motor compatibility. Further physical parameter changes remain explicit manual operations within existing firmware restrictions, informed by applicable documentation and independent observations. Saving a working profile still requires physical signal/stop/arming/rotation evidence; sound, SDK state or an elapsed timer alone cannot qualify it. Profile restoration never restores live approval or output.

## Instrument imports

Use **Import instrument capture** to select a local CSV in the native app. No sensor is claimed connected simply because import support exists. Files are bounded to 5 MB. A logic-analyser export may use:

```csv
time_s,GPIO25
0.000,0
0.001,1
0.002,0
0.021,1
0.022,0
0.041,1
0.042,0
```

The channel must explicitly identify the independently probed GPIO25. Generic `Time [s],Channel 0` exports are accepted as unmapped observations and cannot establish GPIO25 output. At least three complete pulses are required. Median pulse/frequency and variation checks are derived from edges; electrical voltage is never inferred from binary levels.

Normalized instrument records use:

```csv
offset_ms,quantity,value,unit,source
0,pwm_frequency,50,Hz,logic analyser GPIO25
0,pwm_pulse,1000,us,logic analyser GPIO25
0,signal_voltage,3.28,V,oscilloscope GPIO25
100,rpm,0,RPM,optical tachometer
100,motor_current,0.2,A,current probe
100,esc_temperature,24,C,thermocouple
```

Supported quantities additionally include `battery_voltage,V`, `motor_temperature,C` and `alarm,bool`. An instrument-generated nonzero `alarm` causes priority STOP before storage; ordinary current/temperature readings have no invented ESC-specific alarm thresholds. Configure the instrument's applicable limits independently. NaN/infinity, unknown units and malformed files are rejected. CSV fields must not contain commas/quotes. Instrument calibration, probe mapping, physical setup and time alignment remain limitations. RPM is independent of sound; commanded duty is independent of measured pulses.

## Documentation applicability and remaining unknowns

The research catalog records sources and limitations:

- [WANGCL 40A XT60 seller listing](https://direct-drones.com/products/wangcl-40a-brushless-esc-with-xt60-connector): a product identification lead, not authenticated manufacturer instructions or a firmware/revision match.
- [INB25926 / B0B4K39KHZ third-party manual lead](https://manuals.plus/asin/B0B4K39KHZ): manufacturer provenance and applicability to this physical unit are unestablished. Generic high-throttle calibration instructions are not used.
- [SimonK upstream firmware](https://github.com/sim-/tgy): primary project documentation, with no established WANGCL firmware/PCB match. Do not flash an assumed target.
- [ZTW Beatles manufacturer product](https://www.ztwshop.com/product/ztw-beatles-series-brushless-esc/beatles-40a-brushless-esc.html): another product; explicitly excluded as WANGCL instructions despite similar ratings.
- [ESP-IDF 5.3.3 LEDC documentation](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/ledc.html): applicable to the controller API, not the ESC's input specification. Installed HAL/SDK source was checked for mode and getter APIs.

No authenticated exact-unit manufacturer specification was established. Protocol acceptance, input voltage thresholds, compatible frequency, actual stop/neutral, reproducible power sequence, arming, beep meanings, ESC signal-loss behavior and motor/supply compatibility remain independent unknowns. Evidence is retained with confidence and contradictory observations rather than promoted to a checkbox conclusion.

Required bench work includes a GPIO25 waveform and voltage capture, exact model/PCB identification without invasive energized inspection, repeated power/signal/acoustic captures, and independent RPM/current/temperature measurements. Acoustic recovery is software validation, not evidence that this ESC has armed or rotated safely. No physical motor test or firmware flash was performed during development.

## Development validation

`cargo xtask test` passed 73 host Rust tests, 12 frontend unit tests and 8 browser flows, including restricted commands, STOP/watchdog behavior, acoustic recovery, instrument import, persistence, profile restoration and instrument-alarm STOP. Formatting, Clippy and Svelte/TypeScript/accessibility checks passed. Desktop-specific Clippy passed separately. `cargo xtask firmware-build` compiled the actual `xtensa-esp32-espidf` release image; `cargo xtask build` built the native application bundle.

No live ESP32 was queried during this development run. Information above about actual microphone samples came from an existing local saved recording; hardware telemetry collection is implemented for an operator-approved connection. Automated tests use simulated transport and synthetic audio without opening real audio devices. The compiled image was not flashed, and no physical motor experiment was performed. Bench acceptance remains outstanding.
