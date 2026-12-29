# USB serial protocol v1

115200 baud, 8N1, newline-delimited UTF-8 JSON (ASCII payloads emitted), request/response frame limit 4096 bytes, nesting limit 12. The encoder escapes non-ASCII characters, including surrogate pairs. The desktop also accepts valid UTF-8 from older firmware across arbitrary serial read boundaries. Invalid UTF-8, control bytes and oversized frames are rejected through the next terminator; rejection counts and reasons remain visible. Legacy firmware command input stays ASCII. Firmware rejects malformed, unknown, oversized or incompatible commands without refreshing the heartbeat. Frames are processed in bounded slices. Startup and legacy text output may precede the first JSON request; desktop ignores non-JSON boot lines. No frame retransmission may replay throttle commands. Handshake alone is safely retried while waiting for boot.

```json
{"version":1,"id":1,"command":{"type":"handshake"}}
{"version":1,"id":2,"command":{"type":"esc","args":{"type":"mode","args":"Unidirectional"}}}
{"version":1,"id":3,"command":{"type":"esc","args":{"type":"arm"}}}
{"version":1,"id":4,"command":{"type":"esc","args":{"type":"heartbeat"}}}
```

Observe actual arming and wait the configured dwell, continuing heartbeat, before sending `confirm_armed`. An elapsed dwell cannot trigger this command automatically. Other core command variants include `pwm` with an unsigned microsecond integer, `ramp` with `[target_us,duration_ms]`, `signal` with a boolean, `stop`, `disarm`, `freq`, `set_min`, `set_max`, `set_neutral`, `test_range`, `confirm_range`, `heartbeat_timeout`, `calibrate`, and `confirm_calibration`.

Atomic configuration uses `{"type":"configure","args":{"config":{...},"confirm_extended_range":false}}`. Omitted Config fields receive safe defaults, but the complete validated runtime editor sends all fields. Output must be off and device Disarmed. The operator must separately approve `confirm_extended_range:true`; experiment configuration steps always use false.

Every response contains `version`, optional request `id`, `ok`, `message`, optional structured `error`, optional `device` capabilities, and `telemetry`. Unsolicited telemetry has `id:null`. Successful heartbeat ACKs also contain telemetry. Device capabilities include firmware version, build timestamp (Unix seconds), source Git commit or `uncommitted`, chip, protocol version, supported pins/resolution/features, simulator label and compatibility marker. Telemetry includes monotonic device milliseconds, configuration, state, signal, pulse, period, duty counts/percentage, ramp flag, watchdog remaining time, `simulated`, and `measured:false`.

JSON commands require handshake. Protocol mismatch invalidates the session and disables output; a new handshake cannot clear an emergency/fault latch. IDs increase monotonically within a session; duplicate/out-of-order requests are rejected except STOP, which stays safe and idempotent. A new compatible handshake disables output and requires a fresh ARM plus operator confirmation. Desktop validates response and capability versions before considering connection established. Reconnection never resends an active throttle value.

Ordinary text commands from the original firmware remain available for independent diagnostics with an external serial monitor. `HELP` lists them. Their state-machine and watchdog checks are unchanged, including physical arming and range/calibration confirmations. Close the desktop connection before using an external monitor. After the first JSON frame, responses use structured JSON so mixed diagnostics remain readable by the desktop.

The firmware image contains an original-ESP32/protocol marker and its build script rejects any target other than `xtensa-esp32-espidf` / MCU esp32. The image selector also validates ELF class, endianness and Xtensa machine ID. The deployment handshake verifies the expected version and safe state; none of this authenticates an untrusted third-party firmware image.

Capabilities now optionally include `device_id`: the physical controller's factory eFuse MAC (hexadecimal), or a clearly simulated identity. Missing identity remains readable for older protocol-v1 firmware, but cannot qualify automatic profile reuse across launches. The host additionally binds evidence to protocol, firmware version/build/git and simulation status. This identity is for compatibility matching, not cryptographic authentication, and does not identify the attached ESC or motor. No protocol command restores arming or throttle.


## Isolated PWM loopback capability

Firmware advertises `isolated-pwm-capture-gpio32-v1` only after the GPIO32 MCPWM capture driver initializes. Optional `pwm_capture_error` explains an initialization failure. Older firmware and the simulator do not provide this capability.

```json
{"version":1,"id":20,"command":{"type":"pwm_self_test","args":{"isolated_and_wired":true}}}
{"version":1,"id":21,"command":{"type":"pwm_self_test_status","args":{"case_index":0}}}
```

The start request requires a compatible handshake, increasing request ID, explicit ESC signal/battery disconnection and GPIO25–GPIO32 wiring confirmation, Disarmed state and normal signal OFF. It cancels pending work but cannot clear STOP/fault, ARM or extend a motor range. No caller-provided pulse/frequency is accepted. The firmware owns a fixed isolated electrical sweep. Explicit STOP remains priority; one-second heartbeat loss and a 20-second deadline disable this lease. Completion restores the prior timer with output OFF.

Optional response `pwm_test` carries run ID, phase, active/output-requested flags, case count, capture tick resolution and verdict. Optional `pwm_case` returns one completed indexed result with requested settings, independently captured high/low/period/frequency/duty, min/max/jitter, duty-count error and capture/continuity/off-level checks. Cases are retrieved separately to preserve bounded frames. No case is published before its disabled-output checks finish. Ordinary `telemetry.measured` remains false; independent edge measurements exist only in explicitly sourced `pwm_case.measured`. During the isolated lease, output telemetry reflects the diagnostic signal while the normal motor state/configuration stays disarmed and unchanged.

The desktop automatically retrieves completed cases, preserves a local report and refuses to substitute SDK readback or simulation for capture data. See [self-test wiring and limits](pwm-loopback-self-test.md).

## Desktop transmitter API (host IPC, not a wire-version change)

The two-screen app calls `transmitter_control` with `enable`, `confirm_armed`, `disable`, `recover`, `set_throttle {percent}` or simulation-only `simulate_calibration`. The Rust host maps these to existing version-1 firmware operations. Percentage commands use stop/neutral → configured maximum; current operating limits are checked before enqueue and enforced again by firmware. A 25% request in the default 1000–2000 µs span means 1250 µs, not 25% of the restricted range. There is no silent clipping.

`transmitter_save` stores conservative settings for stable controller identity, and `transmitter_load` validates that identity/protocol and applies only while Disarmed / signal OFF. Returning sessions can restore those settings without the old research review. Physical calibration is unavailable without verified applicable instructions; it is not triggered by normal Enable. Ordinary compatibility no longer requires the optional GPIO32 capture capability. Existing on-wire state, heartbeat and STOP rules are unchanged.

Optional GY-91 observation uses capability `gy91-probe-gpio21-22-v1`, operations
`gy91_probe` and `gy91_listen { enabled }`, and the optional `gy91` response field.
Start requires Disarmed / signal OFF; stopping never clears STOP. It identifies
chips and optionally reports uncalibrated MPU-6500/9250/9255 acceleration, rotation rate and
die temperature. Optional `gy91.environment` contains nullable `pressure_hpa`,
`pressure_altitude_m`, `magnetic_ut` (XYZ) and `heading_deg`. Optional chip
failures clear affected measurements and allow motion to continue. No duration limit applies; explicit stop, hidden/left UI, lost
heartbeat, unsafe control state or motion sensor errors end observation. Missing sensor
fields remain compatible with older firmware. See [GY-91 wiring and observation](gy91-sensor.md).
