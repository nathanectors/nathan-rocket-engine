pub mod pwm_test;
use serde::{Deserialize, Serialize};
pub mod command;
pub mod config;
pub mod experiment;
pub mod safety;
use command::Command;
use config::Config;
use safety::CALIBRATION_WINDOW_MS;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Boot,
    Disarmed,
    Arming,
    Ready,
    Running,
    Calibrating,
    Fault,
    EmergencyStop,
}
#[derive(Debug, Clone, Copy)]
struct Ramp {
    from: u32,
    to: u32,
    start: u64,
    duration: u64,
}
#[derive(Debug)]
pub struct Esc {
    config: Config,
    state: State,
    signal: bool,
    pulse: u32,
    last_heartbeat: u64,
    arm_start: u64,
    ramp: Option<Ramp>,
    calibration: Option<u64>,
    pending_since: u64,
    pending_range: Option<(u32, u32)>,
}
impl Default for Esc {
    fn default() -> Self {
        Self::new()
    }
}
impl Esc {
    pub fn new() -> Self {
        Self {
            config: Config::default(),
            state: State::Boot,
            signal: false,
            pulse: 1000,
            last_heartbeat: 0,
            arm_start: 0,
            ramp: None,
            calibration: None,
            pending_since: 0,
            pending_range: None,
        }
    }
    pub fn boot_complete(&mut self) {
        if self.state == State::Boot {
            self.state = State::Disarmed;
        }
    }
    /// Reconnection/version mismatch cannot clear a fault or emergency-stop latch.
    pub fn communications_lost(&mut self) {
        let state = if matches!(self.state, State::Fault | State::EmergencyStop) {
            self.state
        } else {
            State::Disarmed
        };
        self.safe_stop(state);
        self.signal = false;
    }
    pub fn configure(
        &mut self,
        mut config: Config,
        confirm_extended_range: bool,
    ) -> Result<(), &'static str> {
        self.configurable()?;
        config.selected = true;
        config.validate()?;
        let stop = config.stop();
        let (low, high) = match config.mode {
            config::Mode::Unidirectional => (stop, (stop + 100).min(config.max)),
            config::Mode::Bidirectional => (
                stop.saturating_sub(50).max(config.min),
                (stop + 50).min(config.max),
            ),
        };
        if (config.test_min < low || config.test_max > high) && !confirm_extended_range {
            return Err("extended range requires explicit confirmation");
        }
        self.config = config;
        self.pulse = self.config.stop();
        self.pending_range = None;
        Ok(())
    }
    pub fn config(&self) -> &Config {
        &self.config
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn signal(&self) -> bool {
        self.signal
    }
    pub fn pulse(&self) -> u32 {
        self.pulse
    }
    pub fn watchdog_remaining(&self, now: u64) -> u64 {
        if matches!(
            self.state,
            State::Arming | State::Ready | State::Running | State::Calibrating
        ) {
            self.config
                .heartbeat_ms
                .saturating_sub(now.saturating_sub(self.last_heartbeat))
        } else {
            self.config.heartbeat_ms
        }
    }
    pub fn ramping(&self) -> bool {
        self.ramp.is_some()
    }
    pub fn pending_range(&self) -> Option<(u32, u32)> {
        self.pending_range
    }
    fn safe_stop(&mut self, state: State) {
        self.ramp = None;
        self.calibration = None;
        self.pending_range = None;
        self.pulse = self.config.stop();
        self.state = state;
    }
    pub fn fault(&mut self) {
        self.safe_stop(State::Fault);
        self.signal = false;
    }
    fn disarmed(&self) -> Result<(), &'static str> {
        if self.state != State::Disarmed {
            Err("DISARM first")
        } else {
            Ok(())
        }
    }
    fn configurable(&self) -> Result<(), &'static str> {
        self.disarmed()?;
        if self.signal {
            Err("SIGNAL OFF before configuration")
        } else {
            Ok(())
        }
    }
    fn motion(&self, us: u32) -> Result<(), &'static str> {
        if !matches!(self.state, State::Ready | State::Running) || !self.signal {
            return Err("requires operator-confirmed arming and signal ON");
        }
        if us < self.config.test_min || us > self.config.test_max {
            return Err("outside confirmed restricted test range");
        }
        Ok(())
    }
    pub fn execute(&mut self, cmd: Command, now: u64) -> Result<&'static str, &'static str> {
        self.tick(now);
        use Command::*;
        let mut reply = "OK";
        match cmd {
            Help => reply = command::HELP,
            Status | Heartbeat => (),
            Stop => self.safe_stop(State::EmergencyStop),
            Disarm => self.safe_stop(State::Disarmed),
            Signal(false) => {
                self.safe_stop(State::Disarmed);
                self.signal = false;
            }
            Signal(true) => {
                if !matches!(self.state, State::Arming | State::Ready | State::Running) {
                    return Err("ARM first; signal starts disabled");
                }
                self.signal = true;
            }
            Arm => {
                self.disarmed()?;
                if !self.config.selected {
                    return Err("select SET MODE explicitly before ARM");
                }
                self.config.validate()?;
                self.safe_stop(State::Arming);
                self.signal = true;
                self.arm_start = now;
                self.pulse = self.config.arming_pulse.unwrap_or(self.config.stop());
                reply = "Safe pulse active. Listen to ESC; after 3 seconds use CONFIRM_ARMED only if physical arming is observed.";
            }
            ConfirmArmed => {
                if self.state != State::Arming
                    || now.saturating_sub(self.arm_start) < self.config.arming_duration_ms
                {
                    return Err("requires ARM, 3-second dwell, and observed physical arming");
                }
                self.state = State::Ready;
                self.pulse = self.config.stop();
            }
            Pwm(us) => {
                self.motion(us)?;
                self.ramp = None;
                self.pulse = us;
                self.state = if us == self.config.stop() {
                    State::Ready
                } else {
                    State::Running
                };
            }
            Ramp(us, duration) => {
                self.motion(us)?;
                if !(1..=60000).contains(&duration) {
                    return Err("ramp duration must be 1..60000 ms");
                }
                self.ramp = Some(self::Ramp {
                    from: self.pulse,
                    to: us,
                    start: now,
                    duration: duration as u64,
                });
                self.state = State::Running;
            }
            Calibrate => {
                self.configurable()?;
                if !self.config.selected || self.config.mode != config::Mode::Unidirectional {
                    return Err("calibration requires explicit UNIDIRECTIONAL profile");
                }
                self.safe_stop(State::Calibrating);
                self.pending_since = now;
                reply = "WARNING: CONFIRM_CALIBRATION within 10s applies MAX for 3s, then MIN for 3s, then disarms. Remove propeller/load; unknown ESC protocol. Keep HEARTBEAT active. STOP cancels.";
            }
            ConfirmCalibration => {
                if self.state != State::Calibrating || self.calibration.is_some() {
                    return Err("CALIBRATE first; confirmation is single-use");
                }
                self.calibration = Some(now);
                self.signal = true;
                self.pulse = self.config.max;
            }
            TestRange(a, b) => {
                self.configurable()?;
                let mut candidate = self.config.clone();
                candidate.test_min = a;
                candidate.test_max = b;
                candidate.validate()?;
                self.pending_range = Some((a, b));
                self.pending_since = now;
                reply = "Proposed test range pending. CONFIRM_RANGE within 10s explicitly accepts possible high throttle or reverse motion.";
            }
            ConfirmRange => {
                self.configurable()?;
                let (a, b) = self.pending_range.take().ok_or("SET TEST_RANGE first")?;
                self.config.test_min = a;
                self.config.test_max = b;
            }
            other => {
                self.configurable()?;
                let mut c = self.config.clone();
                match other {
                    Freq(n) => c.frequency = n,
                    SetMin(n) => c.min = n,
                    SetMax(n) => c.max = n,
                    SetNeutral(n) => c.neutral = n,
                    HeartbeatTimeout(n) => c.heartbeat_ms = n as u64,
                    Mode(mode) => {
                        c.mode = mode;
                        c.selected = true;
                    }
                    _ => unreachable!(),
                }
                // Every profile edit restores conservative limits and invalidates pending extensions.
                let stop = c.stop();
                c.test_min = match c.mode {
                    config::Mode::Unidirectional => stop,
                    config::Mode::Bidirectional => stop.saturating_sub(50).max(c.min),
                };
                c.test_max = stop
                    .saturating_add(if c.mode == config::Mode::Unidirectional {
                        100
                    } else {
                        50
                    })
                    .min(c.max);
                c.validate()?;
                self.config = c;
                self.pulse = self.config.stop();
                self.pending_range = None;
            }
        }
        self.last_heartbeat = now;
        Ok(reply)
    }
    pub fn tick(&mut self, now: u64) {
        if self.pending_range.is_some()
            && now.saturating_sub(self.pending_since) >= CALIBRATION_WINDOW_MS
        {
            self.pending_range = None;
        }
        if matches!(
            self.state,
            State::Arming | State::Ready | State::Running | State::Calibrating
        ) && now.saturating_sub(self.last_heartbeat) >= self.config.heartbeat_ms
        {
            self.safe_stop(State::Disarmed);
            return;
        }
        if self.state == State::Calibrating {
            if let Some(start) = self.calibration {
                let elapsed = now.saturating_sub(start);
                if elapsed >= 6000 {
                    self.safe_stop(State::Disarmed);
                } else if elapsed >= 3000 {
                    self.pulse = self.config.min;
                }
            } else if now.saturating_sub(self.pending_since) >= CALIBRATION_WINDOW_MS {
                self.safe_stop(State::Disarmed);
            }
        }
        if let Some(r) = self.ramp {
            let elapsed = now.saturating_sub(r.start).min(r.duration);
            let interpolated = (r.from as i64
                + (r.to as i64 - r.from as i64) * elapsed as i64 / r.duration as i64)
                as u32;
            let delta = interpolated.abs_diff(r.from);
            let quantized = delta / self.config.ramp_step_us * self.config.ramp_step_us;
            self.pulse = if elapsed == r.duration {
                r.to
            } else if r.to >= r.from {
                r.from + quantized
            } else {
                r.from - quantized
            };
            if elapsed == r.duration {
                self.ramp = None;
                self.state = if self.pulse == self.config.stop() {
                    State::Ready
                } else {
                    State::Running
                };
            }
        }
    }
}
pub mod serial;
