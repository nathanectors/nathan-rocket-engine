use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Command {
    Help,
    Status,
    Arm,
    ConfirmArmed,
    Disarm,
    Stop,
    Pwm(u32),
    Freq(u32),
    SetMin(u32),
    SetMax(u32),
    SetNeutral(u32),
    Mode(super::config::Mode),
    Ramp(u32, u32),
    Signal(bool),
    Calibrate,
    ConfirmCalibration,
    Heartbeat,
    TestRange(u32, u32),
    ConfirmRange,
    HeartbeatTimeout(u32),
}
impl Command {
    pub fn parse(line: &str) -> Result<Self, &'static str> {
        use Command::*;
        fn num(s: &str) -> Result<u32, &'static str> {
            if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
                return Err("expected unsigned decimal integer");
            }
            s.parse().map_err(|_| "integer overflow")
        }
        let uppercase = line.to_ascii_uppercase();
        let words: Vec<_> = uppercase.split_whitespace().collect();
        Ok(match words.as_slice() {
            ["HELP"] => Help,
            ["STATUS"] => Status,
            ["ARM"] => Arm,
            ["CONFIRM_ARMED"] => ConfirmArmed,
            ["DISARM"] => Disarm,
            ["STOP"] => Stop,
            ["PWM", n] => Pwm(num(n)?),
            ["FREQ", n] => Freq(num(n)?),
            ["SET", "MIN", n] => SetMin(num(n)?),
            ["SET", "MAX", n] => SetMax(num(n)?),
            ["SET", "NEUTRAL", n] => SetNeutral(num(n)?),
            ["SET", "MODE", "UNIDIRECTIONAL"] => Mode(super::config::Mode::Unidirectional),
            ["SET", "MODE", "BIDIRECTIONAL"] => Mode(super::config::Mode::Bidirectional),
            ["RAMP", n, d] => Ramp(num(n)?, num(d)?),
            ["SIGNAL", "OFF"] => Signal(false),
            ["SIGNAL", "ON"] => Signal(true),
            ["CALIBRATE"] => Calibrate,
            ["CONFIRM_CALIBRATION"] => ConfirmCalibration,
            ["HEARTBEAT"] => Heartbeat,
            ["SET", "TEST_RANGE", a, b] => TestRange(num(a)?, num(b)?),
            ["CONFIRM_RANGE"] => ConfirmRange,
            ["SET", "HEARTBEAT", n] => HeartbeatTimeout(num(n)?),
            _ => return Err("unknown command or wrong argument count; HELP"),
        })
    }
}
pub const HELP: &str = "HELP | STATUS | ARM | CONFIRM_ARMED | DISARM | STOP | PWM <us> | FREQ <Hz> | SET MIN/MAX/NEUTRAL <us> | SET MODE UNIDIRECTIONAL/BIDIRECTIONAL | RAMP <us> <ms> | SIGNAL OFF/ON | CALIBRATE | CONFIRM_CALIBRATION | HEARTBEAT | SET HEARTBEAT <500..60000 ms> | SET TEST_RANGE <min_us> <max_us> | CONFIRM_RANGE";
