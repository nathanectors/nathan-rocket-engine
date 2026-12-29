pub mod environment;
pub use esc_core::command::Command;
use esc_core::{
    config::{pulse_to_duty, Config},
    Esc, State,
};
use serde::{Deserialize, Serialize};
pub const VERSION: u16 = 1;
pub const MAX_LINE: usize = 4096;
pub use esc_core::pwm_test;
pub const GY91_FEATURE: &str = "gy91-probe-gpio21-22-v1";
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Gy91Probe {
    pub timestamp_ms: u64,
    pub active: bool,
    #[serde(default)]
    pub listening: bool,
    #[serde(default)]
    pub motion: Option<Gy91Motion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<environment::Environment>,
    pub results: Vec<Gy91Chip>,
    pub message: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gy91Chip {
    pub address: u8,
    pub register: u8,
    pub chip_id: Option<u8>,
    pub recognized: bool,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gy91Motion {
    pub timestamp_ms: u64,
    pub acceleration_g: [f32; 3],
    pub angular_velocity_dps: [f32; 3],
    pub die_temperature_c: f32,
}
/// MPU-6500/9250/9255 big-endian burst at 0x3B, explicitly configured ±2 g and ±250 °/s.
pub fn decode_gy91_motion(bytes: &[u8; 14], timestamp_ms: u64) -> Gy91Motion {
    let word = |i| f32::from(i16::from_be_bytes([bytes[i], bytes[i + 1]]));
    Gy91Motion {
        timestamp_ms,
        acceleration_g: [word(0) / 16384.0, word(2) / 16384.0, word(4) / 16384.0],
        angular_velocity_dps: [word(8) / 131.0, word(10) / 131.0, word(12) / 131.0],
        die_temperature_c: word(6) / 333.87 + 21.0,
    }
}
pub const MARKER: &str = "nathan-esc-protocol-v1";
pub const IMAGE_MARKER: &str = concat!(
    "nathan-esc-protocol-v1;target=xtensa-esp32-espidf;firmware=",
    env!("CARGO_PKG_VERSION")
);
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Operation {
    Gy91Probe,
    Gy91Listen {
        enabled: bool,
    },
    PwmSelfTest {
        isolated_and_wired: bool,
    },
    PwmSelfTestStatus {
        case_index: u8,
    },
    Handshake,
    Esc(Command),
    Configure {
        config: Config,
        confirm_extended_range: bool,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u16,
    pub id: u64,
    pub command: Operation,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ErrorCode {
    ProtocolMismatch,
    HandshakeRequired,
    InvalidCommand,
    StaleRequest,
    HardwareFault,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capabilities {
    #[serde(default)]
    pub pwm_capture_error: Option<String>,
    #[serde(default)]
    pub device_id: Option<String>,
    pub firmware_version: String,
    pub build_timestamp: String,
    pub git_commit: String,
    pub chip: String,
    pub protocol_version: u16,
    pub pwm_pins: Vec<u8>,
    pub resolution_bits: u8,
    pub features: Vec<String>,
    pub simulated: bool,
    pub compatibility_marker: String,
}
impl Capabilities {
    pub fn new(simulated: bool, build: &str, git: &str) -> Self {
        Self {
            pwm_capture_error: None,
            device_id: simulated.then(|| "laboratory-simulator-v1".into()),
            firmware_version: env!("CARGO_PKG_VERSION").into(),
            build_timestamp: build.into(),
            git_commit: git.into(),
            chip: "esp32-xtensa".into(),
            protocol_version: VERSION,
            pwm_pins: vec![25],
            resolution_bits: 16,
            features: [
                "ledc",
                "watchdog",
                "operator-confirmation",
                "restricted-range",
                "ramp",
                "calibration",
                "legacy-console",
            ]
            .map(String::from)
            .to_vec(),
            simulated,
            compatibility_marker: IMAGE_MARKER.into(),
        }
    }
}
/// SDK readback is distinct from a physically measured waveform.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeripheralStatus {
    pub source: String,
    pub pin: u8,
    pub resolution_bits: u8,
    pub requested_hz: u32,
    pub readback_hz: u32,
    pub readback_duty: u32,
    pub expected_duty: u32,
    pub consistent: bool,
}
impl PeripheralStatus {
    pub fn matches(&self, config: &Config, signal: bool, pulse: u32) -> bool {
        config.validate().is_ok()
            && self.consistent
            && self.pin == 25
            && self.resolution_bits == 16
            && self.requested_hz == config.frequency
            && self.readback_hz.abs_diff(config.frequency) <= 1
            && self.readback_duty == self.expected_duty
            && self.expected_duty
                == if signal {
                    pulse_to_duty(pulse, config.frequency, 16).unwrap_or(u32::MAX)
                } else {
                    0
                }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Telemetry {
    #[serde(default)]
    pub peripheral: Option<PeripheralStatus>,
    pub timestamp_ms: u64,
    pub state: State,
    pub config: Config,
    pub signal: bool,
    pub pulse_us: u32,
    pub period_us: f64,
    pub duty_counts: u32,
    pub duty_percent: f64,
    pub ramping: bool,
    pub simulated: bool,
    pub measured: bool,
    pub watchdog_remaining_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gy91: Option<Gy91Probe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pwm_test: Option<pwm_test::Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pwm_case: Option<pwm_test::CaseResult>,
    pub version: u16,
    pub id: Option<u64>,
    pub ok: bool,
    pub message: String,
    pub error: Option<ErrorCode>,
    pub device: Option<Capabilities>,
    pub telemetry: Telemetry,
}
pub fn telemetry(esc: &Esc, now: u64, simulated: bool) -> Telemetry {
    let duty = if esc.signal() {
        pulse_to_duty(esc.pulse(), esc.config().frequency, 16).unwrap_or(0)
    } else {
        0
    };
    Telemetry {
        peripheral: simulated.then(|| PeripheralStatus {
            source: "simulated peripheral".into(),
            pin: 25,
            resolution_bits: 16,
            requested_hz: esc.config().frequency,
            readback_hz: esc.config().frequency,
            readback_duty: duty,
            expected_duty: duty,
            consistent: true,
        }),
        timestamp_ms: now,
        state: esc.state(),
        config: esc.config().clone(),
        signal: esc.signal(),
        pulse_us: esc.pulse(),
        period_us: 1_000_000.0 / esc.config().frequency as f64,
        duty_counts: duty,
        duty_percent: duty as f64 / 65536.0 * 100.0,
        ramping: esc.ramping(),
        simulated,
        measured: false,
        watchdog_remaining_ms: esc.watchdog_remaining(now),
    }
}
pub struct Device {
    pub esc: Esc,
    pub capabilities: Capabilities,
    session: bool,
    last_id: Option<u64>,
}
impl Device {
    pub fn new(capabilities: Capabilities) -> Self {
        let mut esc = Esc::new();
        esc.boot_complete();
        Self {
            esc,
            capabilities,
            session: false,
            last_id: None,
        }
    }
    pub fn response(
        &self,
        id: Option<u64>,
        now: u64,
        result: Result<String, (ErrorCode, String)>,
        device: bool,
    ) -> Response {
        let (ok, message, error) = match result {
            Ok(m) => (true, m, None),
            Err((e, m)) => (false, m, Some(e)),
        };
        Response {
            gy91: None,
            pwm_test: None,
            pwm_case: None,
            version: VERSION,
            id,
            ok,
            message,
            error,
            device: device.then(|| self.capabilities.clone()),
            telemetry: telemetry(&self.esc, now, self.capabilities.simulated),
        }
    }
    pub fn tick(&mut self, now: u64) -> Response {
        self.esc.tick(now);
        self.response(
            None,
            now,
            Ok("telemetry; commanded values only".into()),
            false,
        )
    }
    pub fn handle(&mut self, request: Request, now: u64) -> Response {
        self.esc.tick(now);
        let handshake = matches!(request.command, Operation::Handshake);
        let result = if request.version != VERSION {
            self.session = false;
            self.esc.communications_lost();
            Err((
                ErrorCode::ProtocolMismatch,
                "incompatible protocol; output disabled".into(),
            ))
        } else if handshake {
            self.esc.communications_lost();
            self.session = true;
            self.last_id = Some(request.id);
            Ok("handshake; fresh ARM and physical confirmation required".into())
        } else if !self.session {
            Err((ErrorCode::HandshakeRequired, "handshake required".into()))
        } else if self.last_id.is_some_and(|id| request.id <= id)
            && !matches!(request.command, Operation::Esc(Command::Stop))
        {
            Err((
                ErrorCode::StaleRequest,
                "duplicate/out-of-order request rejected".into(),
            ))
        } else {
            self.last_id = Some(self.last_id.unwrap_or(0).max(request.id));
            let result = match request.command {
                Operation::Esc(c) => self.esc.execute(c, now).map(str::to_owned),
                Operation::Configure {
                    config,
                    confirm_extended_range,
                } => self
                    .esc
                    .configure(config, confirm_extended_range)
                    .map(|_| "configuration applied; explicit ARM required".into()),
                Operation::PwmSelfTest { isolated_and_wired } => {
                    if !self
                        .capabilities
                        .features
                        .iter()
                        .any(|f| f == pwm_test::FEATURE)
                    {
                        Err("This firmware has no physical GPIO32 capture capability")
                    } else {
                        pwm_test::authorize(self.esc.state(), self.esc.signal(), isolated_and_wired)
                            .and_then(|_| {
                                self.esc.execute(Command::Disarm, now).map(|_| {
                                    "Isolated loopback accepted; pending work cancelled, no ARM"
                                        .into()
                                })
                            })
                    }
                }
                Operation::Gy91Listen { enabled: false } => Ok("Sensor observation stopped".into()),
                Operation::Gy91Probe | Operation::Gy91Listen { enabled: true } => {
                    if self.capabilities.simulated
                        || !self.capabilities.features.iter().any(|f| f == GY91_FEATURE)
                    {
                        Err("Install GY-91 probe firmware; simulation cannot provide sensor evidence")
                    } else if self.esc.state() != State::Disarmed || self.esc.signal() {
                        Err("GY-91 probe requires Disarmed and signal OFF")
                    } else {
                        Ok(match request.command {
                            Operation::Gy91Probe => {
                                "GY-91 identification probe requested; no sensor configuration writes"
                            }
                            _ => "GY-91 live readings requested; checking chip ID before configuration",
                        }
                        .into())
                    }
                }
                Operation::PwmSelfTestStatus { .. } => Ok("Isolated PWM test status".into()),
                Operation::Handshake => unreachable!(),
            };
            result.map_err(|m| (ErrorCode::InvalidCommand, m.into()))
        };
        self.response(Some(request.id), now, result, handshake)
    }
    pub fn line(&mut self, line: &str, now: u64) -> Response {
        if line.len() > MAX_LINE {
            return self.response(
                None,
                now,
                Err((ErrorCode::InvalidCommand, "oversized request".into())),
                false,
            );
        }
        let mut depth = 0u32;
        let mut quoted = false;
        let mut escaped = false;
        for byte in line.bytes() {
            if quoted {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    quoted = false;
                }
            } else if byte == b'"' {
                quoted = true;
            } else if byte == b'{' || byte == b'[' {
                depth += 1;
                if depth > 12 {
                    return self.response(
                        None,
                        now,
                        Err((
                            ErrorCode::InvalidCommand,
                            "JSON nesting exceeds bounded parser limit".into(),
                        )),
                        false,
                    );
                }
            } else if byte == b'}' || byte == b']' {
                depth = depth.saturating_sub(1);
            }
        }
        match serde_json::from_str::<Request>(line) {
            Ok(r) => self.handle(r, now),
            Err(e) => self.response(
                None,
                now,
                Err((
                    ErrorCode::InvalidCommand,
                    format!("invalid JSON request: {e}"),
                )),
                false,
            ),
        }
    }
}
pub fn encode<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    use std::fmt::Write;
    let json = serde_json::to_string(value)?;
    let mut wire = String::with_capacity(json.len() + 1);
    for character in json.chars() {
        if character.is_ascii() {
            wire.push(character);
        } else {
            for unit in character.encode_utf16(&mut [0; 2]) {
                write!(&mut wire, "\\u{unit:04x}").expect("formatting into String cannot fail");
            }
        }
    }
    wire.push('\n');
    Ok(wire)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn device() -> Device {
        Device::new(Capabilities::new(true, "test", "test"))
    }
    #[test]
    fn motion_burst_decodes_signed_axes_and_known_scales() {
        let words: [i16; 7] = [16384, -16384, 8192, 0, 131, -262, i16::MIN];
        let mut bytes = [0; 14];
        for (i, word) in words.iter().enumerate() {
            bytes[i * 2..i * 2 + 2].copy_from_slice(&word.to_be_bytes());
        }
        let sample = decode_gy91_motion(&bytes, 1234);
        assert_eq!(sample.acceleration_g, [1.0, -1.0, 0.5]);
        assert_eq!(sample.angular_velocity_dps[0], 1.0);
        assert_eq!(sample.angular_velocity_dps[1], -2.0);
        assert!((sample.angular_velocity_dps[2] + 250.1374).abs() < 0.001);
        assert_eq!(sample.die_temperature_c, 21.0);
        assert_eq!(sample.timestamp_ms, 1234);
    }
    #[test]
    fn motion_observation_never_clears_stop_or_runs_in_simulation() {
        let mut d = device();
        d.capabilities.features.push(GY91_FEATURE.into());
        let mut id = 0;
        let mut send = |d: &mut Device, command| {
            id += 1;
            d.handle(
                Request {
                    version: VERSION,
                    id,
                    command,
                },
                id,
            )
        };
        assert!(send(&mut d, Operation::Handshake).ok);
        assert!(!send(&mut d, Operation::Gy91Listen { enabled: true }).ok);
        d.capabilities.simulated = false;
        assert!(send(&mut d, Operation::Gy91Listen { enabled: true }).ok);
        assert!(!d.esc.signal());
        assert!(send(&mut d, Operation::Esc(Command::Stop)).ok);
        assert!(!send(&mut d, Operation::Gy91Listen { enabled: true }).ok);
        assert!(send(&mut d, Operation::Gy91Listen { enabled: false }).ok);
        assert_eq!(d.esc.state(), State::EmergencyStop);
        assert!(!d.esc.signal());
    }
    #[test]
    fn sensor_probe_requires_physical_capability_and_preserves_stop() {
        let mut d = device();
        let send = |d: &mut Device, id, command| {
            d.handle(
                Request {
                    version: VERSION,
                    id,
                    command,
                },
                id,
            )
        };
        assert!(!send(&mut d, 1, Operation::Gy91Probe).ok);
        assert!(send(&mut d, 2, Operation::Handshake).ok);
        assert!(!send(&mut d, 3, Operation::Gy91Probe).ok);
        d.capabilities.features.push(GY91_FEATURE.into());
        assert!(!send(&mut d, 4, Operation::Gy91Probe).ok); // simulation cannot provide evidence
        d.capabilities.simulated = false;
        assert!(send(&mut d, 5, Operation::Gy91Probe).ok);
        assert_eq!(d.esc.state(), State::Disarmed);
        assert!(!d.esc.signal());
        d.esc
            .execute(Command::Mode(esc_core::config::Mode::Unidirectional), 5)
            .unwrap();
        assert!(send(&mut d, 6, Operation::Esc(Command::Arm)).ok);
        assert!(!send(&mut d, 7, Operation::Gy91Probe).ok);
        assert!(send(&mut d, 8, Operation::Esc(Command::Stop)).ok);
        let stopped_signal = d.esc.signal();
        assert!(!send(&mut d, 9, Operation::Gy91Probe).ok);
        assert_eq!(d.esc.state(), State::EmergencyStop);
        assert_eq!(d.esc.signal(), stopped_signal);
    }
    #[test]
    fn sensor_probe_optional_results_fit_bounded_protocol() {
        let d = device();
        let mut r = d.response(Some(1), 0, Ok("probe".into()), false);
        let old = encode(&r).unwrap();
        assert!(!old.contains("gy91"));
        assert!(serde_json::from_str::<Response>(&old)
            .unwrap()
            .gy91
            .is_none());
        r.gy91 = Some(Gy91Probe {
            timestamp_ms: 100,
            active: false,
            results: vec![Gy91Chip {
                address: 0x68,
                register: 0x75,
                chip_id: Some(0x71),
                recognized: true,
                error: None,
            }],
            message: "Identification only".into(),
            motion: Some(decode_gy91_motion(&[0xff; 14], 100)),
            ..Default::default()
        });
        let frame = encode(&r).unwrap();
        assert!(frame.len() < MAX_LINE);
        assert_eq!(
            serde_json::from_str::<Response>(&frame)
                .unwrap()
                .gy91
                .unwrap()
                .results[0]
                .chip_id,
            Some(0x71)
        );
    }
    #[test]
    fn round_trip_and_ids() {
        let r = Request {
            version: VERSION,
            id: 7,
            command: Operation::Esc(Command::Pwm(1050)),
        };
        let json = encode(&r).unwrap();
        assert!(json.ends_with('\n'));
        let r: Request = serde_json::from_str(&json).unwrap();
        assert_eq!(r.id, 7);
        let mut d = device();
        let h = d.handle(
            Request {
                version: VERSION,
                id: 1,
                command: Operation::Handshake,
            },
            0,
        );
        assert!(h.ok);
        assert!(h.device.unwrap().simulated);
        let s = encode(&h.telemetry).unwrap();
        assert!(!s.contains("NaN"));
    }
    #[test]
    fn mismatch_disarms_and_replay_is_rejected() {
        let mut d = device();
        assert!(
            !d.handle(
                Request {
                    version: VERSION,
                    id: 1,
                    command: Operation::Esc(Command::Arm)
                },
                0
            )
            .ok
        );
        assert!(
            d.handle(
                Request {
                    version: VERSION,
                    id: 1,
                    command: Operation::Handshake
                },
                0
            )
            .ok
        );
        let bad = d.handle(
            Request {
                version: 99,
                id: 2,
                command: Operation::Esc(Command::Arm),
            },
            1,
        );
        assert_eq!(bad.error, Some(ErrorCode::ProtocolMismatch));
        assert!(!bad.telemetry.signal);
        assert_eq!(bad.telemetry.state, State::Disarmed);
        d.handle(
            Request {
                version: VERSION,
                id: 3,
                command: Operation::Handshake,
            },
            2,
        );
        assert_eq!(
            d.handle(
                Request {
                    version: VERSION,
                    id: 3,
                    command: Operation::Esc(Command::Arm)
                },
                3
            )
            .error,
            Some(ErrorCode::StaleRequest)
        );
    }
    #[test]
    fn malformed_and_unknown_are_rejected() {
        let mut d = device();
        for s in [
            "{",
            "{}",
            "{\"version\":1,\"id\":1,\"command\":{\"type\":\"shell\"}}",
        ] {
            assert!(!d.line(s, 0).ok);
        }
    }
    #[test]
    fn mismatch_during_running_disables_output_and_handshake_preserves_fault() {
        let mut d = device();
        for (id, command, now) in [
            (1, Operation::Handshake, 0),
            (
                2,
                Operation::Esc(Command::Mode(esc_core::config::Mode::Unidirectional)),
                0,
            ),
            (3, Operation::Esc(Command::Arm), 0),
            (4, Operation::Esc(Command::Heartbeat), 2000),
            (5, Operation::Esc(Command::ConfirmArmed), 3000),
            (6, Operation::Esc(Command::Pwm(1050)), 3001),
        ] {
            assert!(
                d.handle(
                    Request {
                        version: VERSION,
                        id,
                        command
                    },
                    now
                )
                .ok
            );
        }
        assert_eq!(d.esc.state(), State::Running);
        let r = d.handle(
            Request {
                version: 99,
                id: 7,
                command: Operation::Esc(Command::Pwm(1050)),
            },
            3002,
        );
        assert!(!r.ok);
        assert_eq!(r.telemetry.state, State::Disarmed);
        assert!(!r.telemetry.signal);
        d.esc.fault();
        let r = d.handle(
            Request {
                version: VERSION,
                id: 8,
                command: Operation::Handshake,
            },
            3003,
        );
        assert_eq!(r.telemetry.state, State::Fault);
        assert!(!r.telemetry.signal);
    }
    #[test]
    fn parser_depth_and_length_are_bounded() {
        let mut d = device();
        assert!(!d.line(&"[".repeat(13), 0).ok);
        assert!(!d.line(&" ".repeat(MAX_LINE + 1), 0).ok);
        assert!(
            d.line(
                "{\"version\":1,\"id\":1,\"command\":{\"type\":\"handshake\"}}",
                0
            )
            .ok
        );
    }
    #[test]
    fn isolated_test_requires_capability_confirmation_and_explicit_latch_recovery() {
        let mut d = device();
        assert!(
            d.handle(
                Request {
                    version: VERSION,
                    id: 1,
                    command: Operation::Handshake
                },
                0
            )
            .ok
        );
        assert!(
            !d.handle(
                Request {
                    version: VERSION,
                    id: 2,
                    command: Operation::PwmSelfTest {
                        isolated_and_wired: true
                    }
                },
                1
            )
            .ok
        );
        d.capabilities.features.push(pwm_test::FEATURE.into());
        assert!(
            !d.handle(
                Request {
                    version: VERSION,
                    id: 3,
                    command: Operation::PwmSelfTest {
                        isolated_and_wired: false
                    }
                },
                2
            )
            .ok
        );
        assert!(
            d.handle(
                Request {
                    version: VERSION,
                    id: 4,
                    command: Operation::Esc(Command::Stop)
                },
                3
            )
            .ok
        );
        assert!(
            !d.handle(
                Request {
                    version: VERSION,
                    id: 5,
                    command: Operation::PwmSelfTest {
                        isolated_and_wired: true
                    }
                },
                4
            )
            .ok
        );
        assert_eq!(d.esc.state(), State::EmergencyStop);
        d.handle(
            Request {
                version: VERSION,
                id: 6,
                command: Operation::Esc(Command::Disarm),
            },
            5,
        );
        let r = d.handle(
            Request {
                version: VERSION,
                id: 7,
                command: Operation::PwmSelfTest {
                    isolated_and_wired: true,
                },
            },
            6,
        );
        assert!(r.ok);
        assert!(!d.esc.signal());
        assert!(r.pwm_case.is_none());
        assert!(r.pwm_test.is_none());
        // Portable protocol authorizes only: no synthetic measurements are fabricated.
    }
    #[test]
    fn measured_case_plus_telemetry_fits_bounded_serial_frame() {
        let d = device();
        let mut r = d.response(Some(1), 0, Ok("capture status".into()), false);
        let mut a = pwm_test::Accumulator::new(80_000_000, pwm_test::POINTS[4]);
        for n in 0..26 {
            a.push(pwm_test::Edge {
                ticks: n * 1600000,
                high: true,
            });
            a.push(pwm_test::Edge {
                ticks: n * 1600000 + 80005,
                high: false,
            });
        }
        r.pwm_case = Some(a.finish(4, 500, 0, 0));
        r.pwm_test = Some(pwm_test::Progress {
            run_id: 1,
            active: true,
            phase: "capturing".into(),
            completed: 5,
            total: 15,
            output_enabled: true,
            input_pin: 34,
            capture_hz: 80_000_000,
            verdict: "inconclusive".into(),
            message: "isolated capture".into(),
        });
        let encoded = encode(&r).unwrap();
        assert!(encoded.len() < MAX_LINE);
        assert!(serde_json::from_str::<Response>(&encoded)
            .unwrap()
            .pwm_case
            .unwrap()
            .measured
            .is_some());
    }
    #[test]
    fn no_pulses_status_survives_the_real_serial_line_decoder() {
        let device = device();
        let mut response = device.response(Some(51), 500, Ok("status".into()), false);
        response.pwm_test=Some(pwm_test::Progress{run_id:51,active:false,phase:"completed".into(),completed:1,total:15,output_enabled:false,input_pin:34,capture_hz:80_000_000,verdict:"inconclusive".into(),message:"No complete GPIO34 pulses; sweep stopped and output disabled. Inspect GPIO25–GPIO34 jumper and board pin labels".into()});
        let wire = encode(&response).unwrap();
        let mut decoder = esc_core::serial::LineDecoder::with_limit(MAX_LINE);
        let decoded = wire
            .bytes()
            .filter_map(|byte| decoder.push(byte))
            .collect::<Vec<_>>();
        assert_eq!(decoded.len(), 1);
        assert!(decoded[0].is_ok(), "{:?}", decoded[0]);
        let round_trip: Response = serde_json::from_str(decoded[0].as_ref().unwrap()).unwrap();
        assert_eq!(round_trip.pwm_test.unwrap().verdict, "inconclusive");
    }

    #[test]
    fn ascii_wire_encoding_preserves_bmp_and_supplementary_unicode() {
        let original = "GPIO25–GPIO34 · 1000 µs · 日本語 · 🚀 · \"quoted\"";
        let wire = encode(&original).unwrap();
        assert!(wire.is_ascii());
        assert_eq!(serde_json::from_str::<String>(&wire).unwrap(), original);
    }
    #[test]
    fn desktop_decodes_existing_firmware_utf8_status_without_reflashing() {
        let mut response = device().response(Some(51), 500, Ok("status".into()), false);
        response.pwm_test = Some(pwm_test::Progress {
            run_id: 51,
            active: false,
            phase: "completed".into(),
            completed: 1,
            total: 15,
            output_enabled: false,
            input_pin: 34,
            capture_hz: 80_000_000,
            verdict: "inconclusive".into(),
            message: "No complete GPIO34 pulses; inspect GPIO25–GPIO34 jumper".into(),
        });
        let raw = serde_json::to_string(&response).unwrap() + "\n";
        assert!(!raw.is_ascii());
        assert!(raw.len() < MAX_LINE);
        let mut decoder = esc_core::serial::LineDecoder::with_utf8_limit(MAX_LINE);
        let decoded: Vec<_> = raw.bytes().filter_map(|byte| decoder.push(byte)).collect();
        assert_eq!(decoded.len(), 1);
        let response: Response = serde_json::from_str(decoded[0].as_ref().unwrap()).unwrap();
        assert_eq!(response.pwm_test.unwrap().verdict, "inconclusive");
    }
}
