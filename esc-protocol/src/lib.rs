pub use esc_core::command::Command;
use esc_core::{
    config::{pulse_to_duty, Config},
    Esc, State,
};
use serde::{Deserialize, Serialize};
pub const VERSION: u16 = 1;
pub const MAX_LINE: usize = 2048;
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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Telemetry {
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
    serde_json::to_string(value).map(|mut s| {
        s.push('\n');
        s
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn device() -> Device {
        Device::new(Capabilities::new(true, "test", "test"))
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
}
