//! Isolated PWM capture analysis; never authorizes ESC/motor operation.
use crate::{config::pulse_to_duty, State};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct TestPoint {
    pub frequency_hz: u32,
    pub pulse_us: u32,
}
pub const POINTS: [TestPoint; 15] = [
    TestPoint {
        frequency_hz: 40,
        pulse_us: 1000,
    },
    TestPoint {
        frequency_hz: 40,
        pulse_us: 1500,
    },
    TestPoint {
        frequency_hz: 40,
        pulse_us: 2000,
    },
    TestPoint {
        frequency_hz: 50,
        pulse_us: 999,
    },
    TestPoint {
        frequency_hz: 50,
        pulse_us: 1000,
    },
    TestPoint {
        frequency_hz: 50,
        pulse_us: 1001,
    },
    TestPoint {
        frequency_hz: 50,
        pulse_us: 1500,
    },
    TestPoint {
        frequency_hz: 50,
        pulse_us: 2000,
    },
    TestPoint {
        frequency_hz: 100,
        pulse_us: 1000,
    },
    TestPoint {
        frequency_hz: 100,
        pulse_us: 1500,
    },
    TestPoint {
        frequency_hz: 100,
        pulse_us: 2000,
    },
    TestPoint {
        frequency_hz: 400,
        pulse_us: 1000,
    },
    TestPoint {
        frequency_hz: 400,
        pulse_us: 1500,
    },
    TestPoint {
        frequency_hz: 400,
        pulse_us: 2000,
    },
    TestPoint {
        frequency_hz: 50,
        pulse_us: 1000,
    },
];
pub const FEATURE: &str = "isolated-pwm-capture-gpio32-v1";
pub fn authorize(state: State, signal: bool, isolated_and_wired: bool) -> Result<(), &'static str> {
    if !isolated_and_wired {
        return Err(
            "Disconnect ESC signal AND battery; confirm GPIO25 to GPIO32 loopback on this board",
        );
    }
    if state != State::Disarmed || signal {
        return Err(
            "Explicit recovery to Disarmed / signal OFF required; self-test never clears a latch",
        );
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub run_id: u64,
    pub active: bool,
    pub phase: String,
    pub completed: usize,
    pub total: usize,
    pub output_enabled: bool,
    pub input_pin: u8,
    pub capture_hz: u32,
    pub verdict: String,
    pub message: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Measurement {
    pub samples: u32,
    pub high_us: f64,
    pub low_us: f64,
    pub period_us: f64,
    pub frequency_hz: f64,
    pub duty_percent: f64,
    pub min_high_us: f64,
    pub max_high_us: f64,
    pub high_jitter_us: f64,
    pub period_jitter_us: f64,
    pub duty_count_error: f64,
    pub missing_pulses: u32,
    pub interruptions: u32,
    pub invalid_edges: u32,
    pub dropped_edges: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResult {
    pub index: usize,
    pub requested: TestPoint,
    pub status: String,
    pub measured: Option<Measurement>,
    pub disabled_edges: u32,
    #[serde(default)]
    pub disabled_high: bool,
    pub source: String,
    pub reason: String,
    pub next_action: String,
}
impl CaseResult {
    pub fn check_disabled(&mut self, edges: u32, high: bool) {
        self.disabled_edges += edges;
        self.disabled_high |= high;
        if self.disabled_edges > 0 || self.disabled_high {
            self.status = "fail".into();
            self.reason = "GPIO32 did not remain quiet LOW while LEDC output was disabled".into();
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub ticks: u32,
    pub high: bool,
}
#[derive(Debug, Clone)]
pub struct Accumulator {
    hz: u32,
    point: TestPoint,
    rise: Option<u32>,
    fall: Option<u32>,
    last_level: Option<bool>,
    samples: u32,
    high_sum: f64,
    low_sum: f64,
    period_sum: f64,
    min_high: f64,
    max_high: f64,
    min_period: f64,
    max_period: f64,
    interruptions: u32,
    gap_missing: u32,
    invalid: u32,
}
impl Accumulator {
    pub fn new(hz: u32, point: TestPoint) -> Self {
        Self {
            hz,
            point,
            rise: None,
            fall: None,
            last_level: None,
            samples: 0,
            high_sum: 0.,
            low_sum: 0.,
            period_sum: 0.,
            min_high: f64::INFINITY,
            max_high: 0.,
            min_period: f64::INFINITY,
            max_period: 0.,
            interruptions: 0,
            gap_missing: 0,
            invalid: 0,
        }
    }
    pub fn push(&mut self, edge: Edge) {
        if self.last_level == Some(edge.high) {
            self.invalid += 1;
            self.rise = None;
            self.fall = None;
        }
        self.last_level = Some(edge.high);
        if !edge.high {
            if self.rise.is_some() {
                self.fall = Some(edge.ticks);
            }
            return;
        }
        if let (Some(rise), Some(fall)) = (self.rise, self.fall) {
            let period = edge.ticks.wrapping_sub(rise) as f64;
            let high = fall.wrapping_sub(rise) as f64;
            if high > 0. && period > high && self.hz > 0 && period < self.hz as f64 * 2. {
                let us = 1_000_000. / self.hz as f64;
                let high = high * us;
                let period = period * us;
                self.samples += 1;
                self.high_sum += high;
                self.low_sum += period - high;
                self.period_sum += period;
                self.min_high = self.min_high.min(high);
                self.max_high = self.max_high.max(high);
                self.min_period = self.min_period.min(period);
                self.max_period = self.max_period.max(period);
                let expected = 1_000_000. / self.point.frequency_hz as f64;
                if period > expected * 1.5 {
                    self.interruptions += 1;
                    self.gap_missing += ((period / expected).round() as u32).saturating_sub(1);
                }
            } else {
                self.invalid += 1;
            }
        }
        self.rise = Some(edge.ticks);
        self.fall = None;
    }
    pub fn finish(
        &self,
        index: usize,
        window_ms: u64,
        dropped: u32,
        disabled_edges: u32,
    ) -> CaseResult {
        let mut result=CaseResult {index,requested:self.point,status:"inconclusive".into(),measured:None,disabled_edges,disabled_high:false,source:"ESP32 MCPWM hardware edge capture on GPIO32; physical jumper from GPIO25; shared MCU clock".into(),reason:String::new(),next_action:"Keep ESC disconnected; inspect jumper, common ground and GPIO32 header before retrying".into()};
        if self.samples < 5 || self.hz == 0 {
            result.reason="Insufficient complete captured pulses; output generation or loopback routing is not established".into();
            return result;
        }
        let high = self.high_sum / self.samples as f64;
        let low = self.low_sum / self.samples as f64;
        let period = self.period_sum / self.samples as f64;
        let count_error = (high / period * 65536.
            - pulse_to_duty(self.point.pulse_us, self.point.frequency_hz, 16).unwrap_or(u32::MAX)
                as f64)
            .abs();
        let missing = (self.point.frequency_hz as u64 * window_ms / 1000)
            .saturating_sub(self.samples as u64 + 2)
            .min(u32::MAX as u64) as u32;
        let measured = Measurement {
            samples: self.samples,
            high_us: high,
            low_us: low,
            period_us: period,
            frequency_hz: 1_000_000. / period,
            duty_percent: high / period * 100.,
            min_high_us: self.min_high,
            max_high_us: self.max_high,
            high_jitter_us: self.max_high - self.min_high,
            period_jitter_us: self.max_period - self.min_period,
            duty_count_error: count_error,
            missing_pulses: missing.max(self.gap_missing),
            interruptions: self.interruptions,
            invalid_edges: self.invalid,
            dropped_edges: dropped,
        };
        let expected_period = 1_000_000. / self.point.frequency_hz as f64;
        let count_tolerance = (4_000_000. / self.hz as f64 / period * 65536.).max(0.35);
        let good = (period - expected_period).abs() <= expected_period * 0.0025
            && (high - self.point.pulse_us as f64).abs() <= 1.
            && count_error <= count_tolerance
            && measured.high_jitter_us <= 1.
            && measured.period_jitter_us <= 2.
            && measured.missing_pulses == 0
            && measured.interruptions == 0
            && self.invalid == 0
            && disabled_edges == 0;
        result.status = if dropped > 0 {
            "inconclusive"
        } else if good {
            "pass"
        } else {
            "fail"
        }
        .into();
        result.reason=if dropped>0 {"Capture buffer overflow; timing cannot be certified from incomplete input"}else if good {"Captured pulse/period/duty and jitter match the requested 16-bit output; disabled intervals contained no edges"}else{"Captured timing, rounding, continuity or disabled-output check differs from the requested signal"}.into();
        result.next_action=if good {"Electrical loopback passed for this point; this does not verify ESC voltage compatibility, arming or rotation"}else{"Keep ESC disconnected; inspect captured errors and GPIO wiring; compare with an external logic analyser"}.into();
        result.measured = Some(measured);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn capture(point: TestPoint, shift: i64, skip: Option<u32>) -> Accumulator {
        let hz = 80_000_000;
        let mut a = Accumulator::new(hz, point);
        let period = hz / point.frequency_hz;
        let high = ((pulse_to_duty(point.pulse_us, point.frequency_hz, 16).unwrap() as f64 / 65536.
            * period as f64)
            .round() as i64
            + shift) as u32;
        let start = u32::MAX - 100;
        for n in 0..=point.frequency_hz / 2 {
            if skip == Some(n) {
                continue;
            }
            let t = start.wrapping_add(n * period);
            a.push(Edge {
                ticks: t,
                high: true,
            });
            a.push(Edge {
                ticks: t.wrapping_add(high),
                high: false,
            });
        }
        a
    }
    #[test]
    fn supported_sweep_and_wrapping_capture_match_quantized_requests() {
        for (i, p) in POINTS.iter().enumerate() {
            let r = capture(*p, 0, None).finish(i, 500, 0, 0);
            assert_eq!(r.status, "pass", "{p:?}: {r:?}");
            let m = r.measured.unwrap();
            assert!((m.high_us + m.low_us - m.period_us).abs() < 1e-6);
        }
    }
    #[test]
    fn catches_rounding_missed_pulses_jitter_and_disable_failures() {
        let p = POINTS[4];
        assert_eq!(capture(p, 25, None).finish(0, 500, 0, 0).status, "fail");
        let r = capture(p, 0, Some(5)).finish(0, 500, 0, 0);
        assert_eq!(r.status, "fail");
        assert!(r.measured.unwrap().missing_pulses > 0);
        assert_eq!(
            capture(p, 0, None).finish(0, 500, 1, 0).status,
            "inconclusive"
        );
        assert_eq!(capture(p, 0, None).finish(0, 500, 0, 1).status, "fail");
    }
    #[test]
    fn no_input_and_latches_never_pass() {
        assert_eq!(
            Accumulator::new(80_000_000, POINTS[0])
                .finish(0, 500, 0, 0)
                .status,
            "inconclusive"
        );
        assert!(authorize(State::EmergencyStop, false, true).is_err());
        assert!(authorize(State::Fault, false, true).is_err());
        assert!(authorize(State::Disarmed, false, false).is_err());
        assert!(authorize(State::Disarmed, true, true).is_err());
        assert!(authorize(State::Disarmed, false, true).is_ok());
    }
    #[test]
    fn period_jitter_and_stuck_high_during_disable_are_detected() {
        let p = POINTS[4];
        let hz = 80_000_000;
        let mut a = Accumulator::new(hz, p);
        for n in 0..=25 {
            let rise = n * (hz / 50) + if n % 2 == 0 { 200 } else { 0 };
            a.push(Edge {
                ticks: rise,
                high: true,
            });
            a.push(Edge {
                ticks: rise + 80005,
                high: false,
            });
        }
        let result = a.finish(0, 500, 0, 0);
        assert_eq!(result.status, "fail");
        assert!(result.measured.unwrap().period_jitter_us > 2.);
        let mut off = capture(p, 0, None).finish(0, 500, 0, 0);
        off.check_disabled(0, true);
        assert_eq!(off.status, "fail");
        assert!(off.disabled_high);
    }
}
