# USB serial protocol v1

115200 baud, 8N1, newline-delimited UTF-8 JSON (ASCII payloads emitted), request limit 2048 bytes, nesting limit 12. Firmware rejects malformed, unknown, oversized or incompatible commands without refreshing the heartbeat. Frames are processed in bounded slices. Startup and legacy text output may precede the first JSON request; desktop ignores non-JSON boot lines. No frame retransmission may replay throttle commands. Handshake alone is safely retried while waiting for boot.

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
