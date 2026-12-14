# RC transmitter redesign — 30 November 2026

The normal product is Setup → Controller. The old Configure questionnaire, evidence references, diagnostic milestone gates, research hypotheses, planners and experiment designer are removed from the normal frontend. Useful physical capture and logging remain under optional Advanced diagnostics. The large research acoustic panel is replaced by a small microphone observer. Existing Rust research modules and historical profiles remain available for compatibility; none grants or gates normal manual transmitter authority.

## Command and restoration semantics

`lab-host::transmitter` checks protocol/chip/capabilities, explicit authorization and firmware state. Enable selects the current acknowledged configuration and sends ARM; it does not send CONFIRM_ARMED. The latter requires a distinct operator action and firmware dwell. Set throttle requires Ready/Running and signal ON. For unidirectional control it maps 0% to 1000 µs and 1–100% to 1216–1252 µs; bidirectional control retains neutral → configured maximum. It checks current operating limits and rejects unsupported commands rather than clipping or compressing the scale. Bidirectional percentages are explicitly forward from neutral; they do not invent reverse support.

Simulation receives a full-range runtime grant only when explicitly enabled. Physical range extension requires explicit Enable consent (or the optional Setup range action) while disarmed; it grants at most 1252 µs and never enables output. Saved settings are conservative, revisioned, scoped to stable controller identity and protocol, and restore only while Disarmed / signal OFF. Last selected device is remembered even before a profile is saved. Old review-based profiles remain intact; new transmitter settings do not falsely claim physical validation. Explicit loads also accept conservative legacy settings with matching stable controller identity and protocol; they do not import old armed state. STOP/fault prevents Enable and throttle until explicit recovery; recovery sends disarm and signal OFF without restoring a prior command. Slider updates are coalesced to five per second and unsent values are cancelled by STOP/disable.

## ESC documentation assessment

Research on 30 November searched WANGCL 40A, B0B4K39KHZ and INB25926. Hardware description alone does not establish that this unit is exactly INB25926 or identify its firmware variant.

- [WANGCL retailer product listing](https://direct-drones.com/products/wangcl-40a-brushless-esc-with-xt60-connector) advertises throttle calibration but does not provide an authoritative pulse-width/tone-timing procedure. This is a seller description, not manufacturer engineering instructions.
- [EveryMarket listing](https://everymarket.com/products/wangcl-40a-brushless-esc-with-xt60-connector-brushless-motor-electric-speed-controller-bec-output-5v3a-for-rc-car-monster-truck-crawler-truck-drone) associates the product with INB25926 and advertises calibration; direct retrieval was rate-limited. Search-index content is not adopted as a safety specification.
- [Manuals+ WANGCL page](https://manuals.plus/asin/B0B4K39KHZ) describes a generic maximum-then-minimum power-up sequence. It is third-party material with unverified manufacturer provenance, unspecified pulse widths and ambiguous confirmation-tone timing. It is not sufficient authority to execute that sequence on this connected unit. The UI links it as unverified research only.
- Instructions from Flycolor, RC4WD or unrelated 40 A controllers are not interchangeable with this ESC and were not used to approve calibration.

No verified exact-unit manufacturer instructions were found. Consequently physical calibration stays unavailable in the simplified app; simulation-only calibration practice is separately selected and confirmed. This is not a claim that calibration is unnecessary or impossible—its applicable procedure remains unknown. No full-throttle calibration or programming entry is scheduled automatically.

Normal power-on is supplying ESC power under its applicable low-pulse conditions. Arming is its physical acceptance/readiness indication plus the independent controller gate. Endpoint calibration teaches pulse limits; programming mode changes ESC options. Normal control sends pulses inside the currently permitted range. Beeps, silence and timer expiry cannot establish which physical mode is active.

## Firmware audit

The application retains installed `esp-idf-hal 0.45.2`, `esp-idf-svc 0.51.0`, `esp-idf-sys 0.36.1` and ESP-IDF 5.3.3. No new HAL APIs or Arduino layer were introduced.

- `firmware/src/pwm.rs` owns GPIO25, hardware LEDC timer0/channel0 and 16-bit resolution, initially disabled at 50 Hz. `LedcDriver::set_duty` uses the installed SDK update path; disable drives zero duty. Runtime frequency changes disable output first and remain core-gated.
- `esc-core::config::pulse_to_duty` rounds microseconds against 2^16 period ticks. Host tests cover pulse reconstruction, invalid geometry and frequency constraints; percentages remain host command syntax.
- JSON requests share bounded parsing, validated values, version/capability handshake and firmware acknowledgement. Acknowledgement means accepted controller command, never physical ESC acceptance or rotation. SDK duty readback can lag a change until a PWM boundary; transient mismatch is not promoted to independent waveform evidence.
- Firmware `tick` enforces the configured command heartbeat and disables/disarms on loss. Boot/reconnect cannot resume throttle. STOP cancels ramp/calibration/pending range, returns stop/neutral and latches. Signal OFF explicitly removes output; do not equate STOP with a physical battery disconnect.
- Necessary Boot/Disarmed/Arming/Ready/Running/Calibrating/Fault/EmergencyStop states remain in firmware and detailed diagnostics; normal UI uses short action-oriented descriptions.
- The optional isolated GPIO32 capture lease, one-second lease heartbeat, 20-second deadline and disconnect authorization are unchanged. Its capability is not required for ordinary transmitter compatibility.

Primary API references: [ESP-IDF 5.3.3 LEDC](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/ledc.html), [installed HAL version source](https://github.com/esp-rs/esp-idf-hal/blob/v0.45.2/src/ledc.rs). Compilation is not a new physical waveform or motor validation.

## Development validation

Browser tests use only the existing simulator-only localhost adapter, which cannot open real ports or flash. Native dev verification uses `NATHAN_DEV_SIMULATION=1`: a temporary data store, automatic simulator connection and explicit physical-connection/flash/reset rejection. No real serial, microphone, board reset, firmware flash or motor actuation is part of this redesign validation. Screenshots show the two actual new screens; Control is labelled practice, not a physical spinning motor.


Final automated checks: **104 Rust host tests, 19 frontend unit tests and 13 browser flows passed**. Formatting, strict host/native Clippy, Svelte/TypeScript/accessibility and frontend formatting passed. Strict Clippy and release compilation for `xtensa-esp32-espidf` passed; `cargo xtask build` produced the macOS app bundle. Development startup was exercised with the hardware-disabled simulation flag. No physical hardware was used for these checks.

Additional lifecycle cases cover frontend reload during an active command (priority STOP), stale Running telemetry after connection loss (controls disabled and direct Setup access), STOP while a confirmation dialog is open, blank numeric inputs (rejected rather than replaced by serde defaults), and identity-checked legacy profile loads. Saved-settings restoration now has a connection-generation guard: Control opens after restoration and the host refuses Enable while it is pending. The UI shows arming dwell without treating elapsed time as arming, and surfaces controller command rejections outside the raw-log panel.

### Bench-derived motor controller mapping (30 November 2026)

The operator reported rotation at 1216 µs and no rotation at 1215 µs during this unloaded bench session. This is an observed starting boundary for this setup, not an RPM measurement or guaranteed threshold under other conditions.

The unidirectional Controller maps 0% to 1000 µs (stop), and integer commands 1–100% to `round(1216 + 36 × (percent − 1) / 99)` µs. Thus 1% is 1216 µs and 100% is 1252 µs. Click the slider once to select a command, use presets, or enter an exact integer percentage. No automatic startup boost is applied.

Explicitly confirm Enable motor control while disarmed with signal OFF; its dialog includes approval of the motor range. The separate Setup range action remains optional. This grants a volatile 1000–1252 µs operating range; firmware validation, explicit arming confirmation, heartbeat and priority STOP remain enforced. Reconnecting does not restore extended authority. Saving an extended range remains rejected by the conservative profile policy. Enable control and confirm the observed ESC armed indication before using the slider. Zero throttle retains the stop pulse; Disable turns the signal off. Percentages describe commanded PWM, not physical speed or power.
