//! Nonblocking isolated test lease: output ownership never changes the motor state machine.
use crate::{capture::Capture, pwm::Pwm};
use anyhow::Result;
use esc_core::{
    pwm_test::{Accumulator, CaseResult, Progress, POINTS},
    Esc, State,
};
pub struct SelfTest {
    capture: Capture,
    pub progress: Option<Progress>,
    pub cases: Vec<CaseResult>,
    index: usize,
    phase_at: u64,
    accumulator: Accumulator,
    disabled_edges: u32,
    disabled_high: bool,
    restore_hz: u32,
    last_heartbeat: u64,
    started_at: u64,
}
impl SelfTest {
    pub fn new(capture: Capture) -> Self {
        Self {
            capture,
            progress: None,
            cases: vec![],
            index: 0,
            phase_at: 0,
            accumulator: Accumulator::new(1, POINTS[0]),
            disabled_edges: 0,
            disabled_high: false,
            restore_hz: 50,
            last_heartbeat: 0,
            started_at: 0,
        }
    }
    pub fn annotate(&self, response: &mut esc_protocol::Response, pwm: &Pwm) {
        response.pwm_test = self.progress.clone();
        if let Some(progress) = self.progress.as_ref().filter(|p| p.active) {
            response.telemetry.signal = progress.output_enabled;
            response.telemetry.period_us = 1_000_000. / pwm.frequency() as f64;
            response.telemetry.duty_counts = pwm.duty();
            response.telemetry.duty_percent = pwm.duty() as f64 / 65536. * 100.;
            if progress.output_enabled {
                response.telemetry.pulse_us = POINTS[self.index].pulse_us;
            }
        }
    }
    pub fn active(&self) -> bool {
        self.progress.as_ref().is_some_and(|p| p.active)
    }
    pub fn heartbeat(&mut self, now: u64) {
        self.last_heartbeat = now;
    }
    pub fn start(&mut self, pwm: &mut Pwm, esc: &Esc, run_id: u64, now: u64) -> Result<()> {
        esc_core::pwm_test::authorize(esc.state(), esc.signal(), true)
            .map_err(anyhow::Error::msg)?;
        anyhow::ensure!(!self.active(), "A self-test is already active");
        self.started_at = now;
        self.restore_hz = esc.config().frequency;
        self.index = 0;
        self.cases.clear();
        self.phase_at = now;
        self.disabled_edges = 0;
        self.disabled_high = false;
        self.last_heartbeat = now;
        pwm.disable()?;
        self.capture.start()?;
        self.progress = Some(Progress {
            run_id,
            active: true,
            phase: "disabled_before".into(),
            completed: 0,
            total: POINTS.len(),
            output_enabled: false,
            input_pin: 32,
            capture_hz: self.capture.hz,
            verdict: "inconclusive".into(),
            message:
                "Isolated electrical test only; ESC signal and battery must remain disconnected"
                    .into(),
        });
        Ok(())
    }
    pub fn cancel(&mut self, pwm: &mut Pwm, message: &str) -> Result<()> {
        if let Some(progress) = self.progress.as_mut() {
            progress.active = false;
            progress.output_enabled = false;
            progress.phase = "cancelled".into();
            progress.verdict = "inconclusive".into();
            progress.message = message.into();
        }
        let disabled = pwm.disable();
        let stopped = self.capture.stop();
        let restored = pwm.restore_off(self.restore_hz);
        disabled?;
        stopped?;
        restored?;
        Ok(())
    }
    pub fn tick(&mut self, pwm: &mut Pwm, esc: &Esc, now: u64) -> Result<()> {
        if !self.active() {
            for _ in 0..256 {
                if self.capture.pop().is_none() {
                    break;
                }
            }
            return Ok(());
        }
        if now.saturating_sub(self.started_at) > 20000 {
            return self.cancel(
                pwm,
                "20-second isolated test deadline exceeded; output disabled",
            );
        }
        if esc.state() != State::Disarmed
            || esc.signal()
            || now.saturating_sub(self.last_heartbeat) > 1000
        {
            return self.cancel(pwm,"STOP, state change or isolated-test heartbeat loss; output disabled, no automatic recovery");
        }
        let phase = self.progress.as_ref().unwrap().phase.clone();
        let mut edges = 0;
        for _ in 0..256 {
            let Some(edge) = self.capture.pop() else {
                break;
            };
            edges += 1;
            if phase == "capturing" {
                self.accumulator.push(edge);
            }
        }
        if ["disabled_before", "disabled_check"].contains(&phase.as_str()) {
            self.disabled_edges += edges;
            self.disabled_high |= self.capture.high();
        }
        let elapsed = now.saturating_sub(self.phase_at);
        match phase.as_str() {
            "disabled_before" if elapsed >= 60 => {
                pwm.isolated_point(POINTS[self.index])?;
                self.phase_at = now;
                let p = self.progress.as_mut().unwrap();
                p.phase = "warming".into();
                p.output_enabled = true;
            }
            "warming" if elapsed >= 100 => {
                self.capture.clear();
                self.accumulator = Accumulator::new(self.capture.hz, POINTS[self.index]);
                self.phase_at = now;
                self.progress.as_mut().unwrap().phase = "capturing".into();
            }
            "capturing" if elapsed >= 500 => {
                let result = self.accumulator.finish(
                    self.index,
                    elapsed,
                    self.capture.dropped(),
                    self.disabled_edges,
                );
                let mut result = result;
                result.disabled_high = self.disabled_high;
                self.cases.push(result);
                pwm.disable()?;
                self.phase_at = now;
                self.capture.clear();
                self.progress.as_mut().unwrap().output_enabled = false;
                self.progress.as_mut().unwrap().phase = "disabled_after".into();
                // Disabling can create one final falling edge. Exclude only this boundary;
                // then require a completely quiet input through the steady off interval.
            }
            "disabled_after" if elapsed >= 30 => {
                self.disabled_edges = 0;
                self.capture.clear();
                self.phase_at = now;
                self.progress.as_mut().unwrap().phase = "disabled_check".into();
            }
            "disabled_check" if elapsed >= 60 => {
                let case = self.cases.last_mut().unwrap();
                case.check_disabled(self.disabled_edges, self.disabled_high);
                self.index += 1;
                let p = self.progress.as_mut().unwrap();
                p.completed = self.index;
                if self.index == POINTS.len()
                    || self
                        .cases
                        .last()
                        .is_some_and(|case| case.measured.is_none())
                {
                    pwm.restore_off(self.restore_hz)?;
                    self.capture.stop()?;
                    p.active = false;
                    p.phase = "completed".into();
                    p.verdict = if self.cases.iter().any(|c| c.status == "fail") {
                        "fail"
                    } else if self.cases.iter().all(|c| c.status == "pass") {
                        "pass"
                    } else {
                        "inconclusive"
                    }
                    .into();
                    p.message=if self.index==POINTS.len(){"Sweep complete; output disabled and prior timer restored. GPIO32 timing shares MCU clock; ESC operation unverified"}else{"No complete GPIO32 pulses; sweep stopped and output disabled. Inspect GPIO25–GPIO32 jumper and board pin labels"}.into();
                } else {
                    self.disabled_edges = 0;
                    self.disabled_high = false;
                    self.phase_at = now;
                    p.phase = "disabled_before".into();
                }
            }
            _ => {}
        }
        Ok(())
    }
}
