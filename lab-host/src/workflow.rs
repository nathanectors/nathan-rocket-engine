//! Beginner workflow prerequisites live on the host; firmware retains every independent safety check.
use crate::{
    device::Snapshot,
    laboratory::Laboratory,
    store::{timestamp, Profile},
};
use anyhow::{bail, Context, Result};
use esc_core::{config::Config, State};
use esc_protocol::{Command, Operation, VERSION};
use serde::{Deserialize, Serialize};
use std::{
    thread,
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    #[default]
    Setup,
    Configure,
    Run,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Review {
    pub battery: Option<esc_diagnostics::Battery>,
    pub records: Vec<Verification>,
    pub esc_model: String,
    pub protocol: String,
    pub source: String,
    pub reference: String,
    pub wiring_checked: bool,
    pub signal_verified: bool,
    pub stop_verified: bool,
    pub arming_verified: bool,
    pub outcome: String,
    pub observations: String,
    pub beeps: String,
    pub simulated: bool,
    pub observation: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    pub kind: String,
    pub timestamp_ms: u64,
    pub binding: String,
    pub config: Config,
    pub reference: String,
    pub observation: String,
    pub notes: String,
    pub simulated: bool,
}
impl Review {
    pub fn issues(&self, simulated: bool) -> Vec<String> {
        let mut issues = vec![];
        if let Some(battery) = &self.battery {
            if let Err(e) = battery.validate() {
                issues.push(e);
            }
        }
        if self.esc_model.trim().is_empty() {
            issues.push("Enter the ESC model.".into());
        }
        if self.protocol != "PWM" {
            issues.push("This controller supports standard PWM only.".into());
        }
        if !self.wiring_checked {
            issues.push(
                "Check the connections and confirm the motor is secured with no propeller or load."
                    .into(),
            );
        }
        if self.outcome != "pass" {
            issues.push("Record a successful configuration review; failed or inconclusive results cannot enable Run.".into());
        }
        if self.observations.trim().is_empty() {
            issues.push("Record what you observed. Assumptions are not verification.".into());
        }
        if !simulated {
            if self.simulated {
                issues.push("Simulation results cannot verify physical hardware.".into());
            }
            if !["manufacturer", "bench"].contains(&self.source.as_str())
                || self.reference.trim().is_empty()
            {
                issues.push("Identify the manufacturer's instructions or a recorded physical bench verification, with a reference.".into());
            }
            for (ok, message) in [
                (
                    self.signal_verified,
                    "Verify the actual signal timing and voltage compatibility.",
                ),
                (
                    self.stop_verified,
                    "Verify the configured stop / neutral with this ESC.",
                ),
                (
                    self.arming_verified,
                    "Record a physical arming observation; elapsed time is not proof.",
                ),
            ] {
                if !ok {
                    issues.push(message.into());
                }
            }
        }
        issues
    }
}
#[derive(Debug, Clone)]
pub struct Approval {
    pub session: u64,
    pub identity: String,
    pub config: Config,
    pub name: String,
    pub review: Review,
}
#[derive(Debug, Default)]
pub struct Workflow {
    pub step: Step,
    pub session: u64,
    pub approval: Option<Approval>,
    pub reason: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub step: Step,
    pub setup_complete: bool,
    pub configure_complete: bool,
    pub run_available: bool,
    pub issues: Vec<String>,
    pub profile_name: Option<String>,
    pub review: Option<Review>,
    pub session: u64,
}
fn identity(s: &Snapshot) -> String {
    s.device
        .as_ref()
        .map(|d| {
            format!(
                "{}:{}:{}:{}:{}:{}:{}",
                d.device_id
                    .clone()
                    .unwrap_or_else(|| format!("unknown-session-{}", s.connection_id)),
                s.simulated,
                d.chip,
                d.protocol_version,
                d.firmware_version,
                d.git_commit,
                d.build_timestamp
            )
        })
        .unwrap_or_default()
}
fn same(a: &Config, b: &Config) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.selected = false;
    b.selected = false;
    a == b
}
pub fn applicable_review(device: &Snapshot, config: &Config, mut review: Review) -> Review {
    for kind in ["signal", "stop", "arming"] {
        let applicable = review.records.iter().any(|r| {
            if r.kind != kind || r.binding != identity(device) || r.simulated != device.simulated {
                return false;
            }
            let retained = retained_review(
                &r.config,
                config,
                Review {
                    signal_verified: true,
                    stop_verified: true,
                    arming_verified: true,
                    ..Default::default()
                },
            );
            match kind {
                "signal" => retained.signal_verified,
                "stop" => retained.stop_verified,
                _ => retained.arming_verified,
            }
        });
        match kind {
            "signal" => review.signal_verified = applicable,
            "stop" => review.stop_verified = applicable,
            _ => review.arming_verified = applicable,
        }
    }
    review
}
impl Workflow {
    pub fn invalidate(&mut self) {
        self.session += 1;
        self.approval = None;
        self.step = Step::Setup;
    }
    pub fn status(&mut self, s: &Snapshot) -> Status {
        let setup = s.connected
            && s.device.as_ref().is_some_and(|d| {
                d.protocol_version == VERSION
                    && d.chip == "esp32-xtensa"
                    && d.simulated == s.simulated
                    && (s.simulated || d.features.iter().any(|f| f == esc_core::pwm_test::FEATURE))
            });
        let mut issues = self.reason.iter().cloned().collect::<Vec<_>>();
        if !setup {
            issues.push(if s.connected && !s.simulated {
                "Firmware update required: install GPIO32 capture firmware in Setup.".into()
            } else {
                "Connect a controller and check its firmware in Setup.".into()
            });
        }
        let valid = self.approval.as_ref().is_some_and(|a| {
            a.session == self.session
                && a.identity == identity(s)
                && a.review.issues(s.simulated).is_empty()
                && s.telemetry
                    .as_ref()
                    .is_some_and(|t| same(&a.config, &t.config) && t.config.selected)
        });
        if !valid {
            self.approval = None;
        }
        if setup && !valid {
            issues.push(
                "Save a reviewed configuration for this device and its current settings.".into(),
            );
        }
        let fault = s
            .telemetry
            .as_ref()
            .is_some_and(|t| t.state == State::Fault);
        if fault {
            issues.push("The controller reported a fault. Disconnect motor power and inspect Diagnostics before recovery.".into());
        }
        Status {
            step: if !setup {
                Step::Setup
            } else if self.step == Step::Run && !valid {
                Step::Configure
            } else {
                self.step
            },
            setup_complete: setup,
            configure_complete: setup && valid,
            run_available: setup && valid && !fault,
            issues,
            profile_name: self.approval.as_ref().map(|a| a.name.clone()),
            review: self.approval.as_ref().map(|a| a.review.clone()),
            session: self.session,
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Inspection {
    pub review: Option<Review>,
    pub valid: bool,
    pub issues: Vec<String>,
}
/// Verification dependencies: timing changes affect signal, stop and arming; arming edits affect arming only.
pub fn retained_review(old: &Config, new: &Config, mut review: Review) -> Review {
    if old.frequency != new.frequency || old.output_pin != new.output_pin {
        review.signal_verified = false;
        review.stop_verified = false;
        review.arming_verified = false;
    }
    if old.mode != new.mode
        || old.stop() != new.stop()
        || old.test_min != new.test_min
        || old.test_max != new.test_max
        || old.min != new.min
        || old.max != new.max
        || old.neutral != new.neutral
    {
        review.stop_verified = false;
        review.arming_verified = false;
    }
    if old.arming_pulse != new.arming_pulse || old.arming_duration_ms != new.arming_duration_ms {
        review.arming_verified = false;
    }
    review
}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Enable,
    ConfirmArmed,
    Disable,
    SetCommand { percent: u8 },
}
impl Laboratory {
    fn device_snapshot(&self) -> Snapshot {
        self.connection
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.view())
            .unwrap_or_default()
    }
    pub fn invalidate_review(&self) {
        let mut w = self.workflow.lock().unwrap();
        w.approval = None;
        w.step = Step::Configure;
    }
    pub fn navigate(&self, step: Step) -> Result<()> {
        let device = self.device_snapshot();
        let mut workflow = self.workflow.lock().unwrap();
        let status = workflow.status(&device);
        if step == Step::Configure && !status.setup_complete {
            bail!("Connect your controller in Setup first.");
        }
        if step == Step::Run && !status.configure_complete {
            bail!("Complete and save the configuration review before opening Run.");
        }
        if workflow.step == Step::Run
            && step != Step::Run
            && device.telemetry.as_ref().is_some_and(|t| {
                matches!(
                    t.state,
                    State::Arming | State::Ready | State::Running | State::Calibrating
                )
            })
        {
            let _ = self.stop();
        }
        workflow.step = step;
        Ok(())
    }
    pub fn apply_review_settings(&self, config: Config) -> Result<()> {
        self.apply_settings(config, false)
    }
    pub fn apply_settings(&self, config: Config, simulation_extended: bool) -> Result<()> {
        let inspection = self.inspect_settings(config.clone(), simulation_extended)?;
        if !inspection.issues.is_empty() {
            bail!("{}", inspection.issues.join(" "));
        }
        let c = self.connected()?;
        let snapshot = c.view();
        if snapshot.pwm_test.as_ref().is_some_and(|p| p.active) {
            bail!("Stop the isolated PWM self-test before changing controller settings");
        }
        if snapshot
            .telemetry
            .as_ref()
            .is_none_or(|t| t.state != State::Disarmed || t.signal)
        {
            bail!("Disable motor control before applying settings. This does not physically disconnect motor power.");
        }
        self.workflow.lock().unwrap().approval = None;
        c.operation(
            Operation::Configure {
                config: config.clone(),
                confirm_extended_range: simulation_extended,
            },
            simulation_extended,
        )?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            let s = c.view();
            if s.telemetry
                .as_ref()
                .is_some_and(|t| same(&config, &t.config) && t.config.selected)
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(10));
        }
        bail!("The controller did not accept these settings. Check the restricted range and open Diagnostics for details.")
    }
    pub fn save_review(&self, name: String, config: Config, mut review: Review) -> Result<()> {
        config.validate().map_err(anyhow::Error::msg)?;
        let device = self.device_snapshot();
        let mut workflow = self.workflow.lock().unwrap();
        if !workflow.status(&device).setup_complete {
            bail!("Connect and check compatible firmware before saving a verified configuration.");
        }
        if !device
            .telemetry
            .as_ref()
            .is_some_and(|t| same(&config, &t.config) && t.config.selected)
        {
            bail!("Apply these settings to the controller before saving the review.");
        }
        review = applicable_review(&device, &config, review);
        let issues = review.issues(device.simulated);
        if !issues.is_empty() {
            bail!("{}", issues.join(" "));
        }
        if name.trim().is_empty()
            || name.len() > 120
            || review.observations.len() > 4000
            || review.reference.len() > 2000
            || review.esc_model.len() > 120
        {
            bail!("Enter a profile name and keep observations concise.");
        }
        review.simulated = device.simulated;
        let now = timestamp();
        let p = Profile {
            experiment_evidence: self
                .investigation
                .records()
                .into_iter()
                .filter(|r| {
                    r.context.device_id == device.device.as_ref().and_then(|d| d.device_id.clone())
                        && r.simulated == device.simulated
                        && device.device.as_ref().is_some_and(|d| {
                            r.context.firmware
                                == format!(
                                    "{}:{}:{}",
                                    d.firmware_version, d.build_timestamp, d.git_commit
                                )
                        })
                        && same(&r.context.config, &config)
                })
                .collect(),
            battery: review.battery.clone(),
            device: device.device.clone(),
            binding: Some(identity(&device)),
            modified_ms: now,
            validated_ms: Some(now),
            name: name.clone(),
            config: config.clone(),
            verified: if device.simulated {
                vec![]
            } else {
                vec![format!(
                    "Operator review at {}: {}",
                    timestamp(),
                    review.reference
                )]
            },
            unverified: if device.simulated {
                vec!["All physical settings; simulation only".into()]
            } else {
                vec!["No physical speed or sensor measurements available".into()]
            },
            notes: review.observations.clone(),
            review: Some(review.clone()),
        };
        self.store.save_profile(p)?;
        self.acoustics.profile_saved(&config)?;
        self.store.remember(&device.target, &name)?;
        workflow.reason = None;
        workflow.approval = Some(Approval {
            session: workflow.session,
            identity: identity(&device),
            config,
            name,
            review,
        });
        Ok(())
    }
    pub fn record_verification(
        &self,
        config: Config,
        mut review: Review,
        kind: String,
    ) -> Result<Review> {
        if !["signal", "stop", "arming"].contains(&kind.as_str()) {
            bail!("Choose a diagnostic task.");
        }
        let snapshot = self.device_snapshot();
        if !snapshot.connected
            || !snapshot
                .telemetry
                .as_ref()
                .is_some_and(|t| same(&config, &t.config) && t.config.selected)
        {
            bail!("Apply and acknowledge these settings before recording verification.");
        }
        if review.observations.trim().is_empty()
            || (!snapshot.simulated && review.reference.trim().is_empty())
        {
            bail!("Record the actual observation and a physical bench or documentation reference.");
        }
        if review.outcome != "pass" {
            bail!("An inconclusive or failed diagnostic does not verify a setting.");
        }
        if review.observations.len() > 4000 || review.reference.len() > 2000 {
            bail!("Keep diagnostic notes concise.");
        }
        review.records.retain(|r| r.kind != kind);
        review.records.push(Verification {
            kind: kind.clone(),
            timestamp_ms: timestamp(),
            binding: identity(&snapshot),
            config,
            reference: review.reference.clone(),
            observation: review.observation.clone(),
            notes: review.observations.clone(),
            simulated: snapshot.simulated,
        });
        review.simulated = snapshot.simulated;
        match kind.as_str() {
            "signal" => review.signal_verified = true,
            "stop" => review.stop_verified = true,
            _ => review.arming_verified = true,
        }
        Ok(review)
    }
    pub fn review_evidence(&self, config: &Config, review: Review) -> Review {
        applicable_review(&self.device_snapshot(), config, review)
    }
    pub fn inspect_settings(
        &self,
        config: Config,
        simulation_extended: bool,
    ) -> Result<Inspection> {
        let snapshot = self.device_snapshot();
        let mut issues = vec![];
        if simulation_extended && !snapshot.simulated {
            issues
                .push("Broader ranges are available only in simulation in this workspace.".into());
        }
        let mut esc = esc_core::Esc::new();
        esc.execute(Command::Disarm, 0)
            .map_err(anyhow::Error::msg)?;
        if let Err(e) = esc.configure(config.clone(), simulation_extended && snapshot.simulated) {
            issues.push(match e {
                "extended range requires explicit confirmation" => "The firmware restricts unidirectional testing to stop through stop + 100 µs, or bidirectional testing to neutral ± 50 µs. This workspace cannot extend physical limits.".into(),
                _ => e.to_string(),
            });
        }
        if let Some(caps) = snapshot.device {
            if !caps.pwm_pins.contains(&config.output_pin) {
                issues.push("The connected firmware does not support this output pin.".into());
            }
            if let Err(e) =
                esc_core::config::pulse_to_duty(config.max, config.frequency, caps.resolution_bits)
            {
                issues.push(e.into());
            }
        }
        Ok(Inspection {
            review: None,
            valid: issues.is_empty(),
            issues,
        })
    }
    pub fn save_draft(&self, name: String, config: Config, mut review: Review) -> Result<()> {
        let device = self.device_snapshot();
        let validated_ms = self
            .store
            .current_profiles()?
            .into_iter()
            .find(|p| p.name == name)
            .and_then(|p| p.validated_ms);
        review.simulated = device.simulated;
        if let Some(b) = &review.battery {
            b.validate().map_err(anyhow::Error::msg)?;
        }
        self.store.save_profile(Profile {
            battery: review.battery.clone(),
            device: device.device.clone(),
            validated_ms,
            name: name.clone(),
            config,
            notes: review.observations.clone(),
            review: Some(review),
            modified_ms: timestamp(),
            ..Profile::default()
        })?;
        self.store.remember(&device.target, &name)?;
        self.invalidate_review();
        Ok(())
    }
    /// Only saved configuration/evidence is restored. No control command or experiment is restored.
    pub fn select_profile(&self, name: &str) -> Result<Profile> {
        let mut p = self
            .store
            .current_profiles()?
            .into_iter()
            .find(|p| p.name == name)
            .context("Saved profile was not found")?;
        let snapshot = self.device_snapshot();
        p.review = p.review.map(|r| applicable_review(&snapshot, &p.config, r));
        self.store.remember(&snapshot.target, name)?;
        self.invalidate_review();
        Ok(p)
    }
    pub fn restore_profile(&self, name: &str) -> Result<()> {
        let profile = self
            .store
            .current_profiles()?
            .into_iter()
            .find(|p| p.name == name)
            .context("Saved profile was not found")?;
        let snapshot = self.device_snapshot();
        let reason = if snapshot
            .device
            .as_ref()
            .is_none_or(|d| d.device_id.is_none())
        {
            Some("This firmware has no stable controller identity. Verify this controller in Configure; automatic reuse is unavailable.".to_string())
        } else if profile.validated_ms.is_none() || profile.binding.is_none() {
            Some("The saved profile is a draft; complete its diagnostics.".to_string())
        } else if profile.binding.as_deref() != Some(identity(&snapshot).as_str()) {
            Some("Controller identity or firmware changed. Verify signal, stop and arming for this controller.".into())
        } else {
            None
        };
        if let Some(reason) = reason {
            let mut w = self.workflow.lock().unwrap();
            w.reason = Some(reason);
            w.step = Step::Configure;
            return Ok(());
        }
        // Never automatically restore an extended range, even in simulation.
        self.apply_review_settings(profile.config.clone())?;
        let review = applicable_review(
            &snapshot,
            &profile.config,
            profile
                .review
                .context("The saved profile has no verification records")?,
        );
        if !review.issues(snapshot.simulated).is_empty() {
            bail!("The saved verification is incomplete.");
        }
        let mut w = self.workflow.lock().unwrap();
        w.approval = Some(Approval {
            session: w.session,
            identity: identity(&snapshot),
            config: profile.config,
            name: profile.name,
            review,
        });
        w.reason = None;
        w.step = Step::Run;
        Ok(())
    }
    pub fn restore_after_connect(&self, connection_id: u64, name: &str) {
        let result = (|| -> Result<()> {
            let start = Instant::now();
            loop {
                let snapshot = self.device_snapshot();
                if snapshot.connection_id != connection_id {
                    return Ok(());
                }
                if snapshot.connected {
                    break;
                }
                if start.elapsed() > Duration::from_secs(4) {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(20));
            }
            if self.store.current_profiles()?.iter().any(|p| {
                p.name == name
                    && p.binding
                        .as_ref()
                        .is_some_and(|b| b.starts_with("transmitter-v1:"))
            }) {
                self.transmitter_load(name)?;
                return Ok(());
            }
            self.restore_profile(name)?;
            Ok(())
        })();
        let _ = self.restoring_settings.compare_exchange(
            connection_id,
            0,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        );
        if let Err(e) = result {
            let mut w = self.workflow.lock().unwrap();
            w.reason = Some(e.to_string());
            w.step = Step::Configure;
        }
    }
    pub fn restore_startup(&self, physical_allowed: bool) -> Result<()> {
        let (target, _name) = self.store.selection()?;
        if target.is_empty() {
            return Ok(());
        }
        if target == "simulator" {
            self.connect(&target, false)?;
        } else if physical_allowed
            && crate::device::ports()?
                .iter()
                .any(|p| p.name == target && p.likely_esp32)
        {
            // User requested reconnecting the previously selected device. Handshake disables output.
            self.connect(&target, true)?;
        }
        Ok(())
    }
    pub fn control(&self, action: Control, authorized: bool) -> Result<()> {
        let device = self.device_snapshot();
        let c = self.connected()?;
        if matches!(action, Control::Disable) {
            // Explicit recovery, followed by signal off, uses the existing firmware commands.
            c.operation(Operation::Esc(Command::Disarm), false)?;
            return c.operation(Operation::Esc(Command::Signal(false)), false);
        }
        if device.pwm_test.as_ref().is_some_and(|p| p.active) {
            bail!("Stop the isolated PWM self-test before enabling motor control");
        }
        if !self.workflow.lock().unwrap().status(&device).run_available {
            bail!("Run is locked. Reconnect if needed, then review and save the current configuration.");
        }
        if !authorized {
            bail!("Explicit operator authorization is required before enabling or changing the motor command.");
        }
        let command = match action {
            Control::Enable => Command::Arm,
            Control::ConfirmArmed => Command::ConfirmArmed,
            Control::SetCommand { percent } => {
                if percent > 100 {
                    bail!("Choose a command from 0 to 100 percent of the restricted range.");
                }
                let t = device
                    .telemetry
                    .context("Controller status is unavailable")?;
                // Normal Run is forward from the configured stop, within existing limits. No new reverse capability or range extension.
                let stop = t.config.stop();
                let pulse = stop + (t.config.test_max - stop) * u32::from(percent) / 100;
                Command::Pwm(pulse)
            }
            Control::Disable => unreachable!(),
        };
        c.operation(Operation::Esc(command), true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Connection;
    #[test]
    fn physical_setup_requires_current_capture_pin_capability() {
        let mut snapshot = Snapshot {
            connected: true,
            simulated: false,
            ..Default::default()
        };
        let mut caps = esc_protocol::Capabilities::new(false, "test", "old");
        caps.features.push("isolated-pwm-capture-gpio34-v1".into());
        snapshot.device = Some(caps);
        let mut workflow = Workflow::default();
        assert!(!workflow.status(&snapshot).setup_complete);
        snapshot
            .device
            .as_mut()
            .unwrap()
            .features
            .push(esc_core::pwm_test::FEATURE.into());
        assert!(workflow.status(&snapshot).setup_complete);
        snapshot
            .device
            .as_mut()
            .unwrap()
            .features
            .retain(|f| f != esc_core::pwm_test::FEATURE);
        snapshot.simulated = true;
        snapshot.device.as_mut().unwrap().simulated = true;
        assert!(workflow.status(&snapshot).setup_complete);
    }
    fn simulation() -> (Laboratory, Connection) {
        static NEXT_TEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "workspace-{}-{}-{}",
            std::process::id(),
            timestamp(),
            NEXT_TEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let lab = Laboratory::new(dir).unwrap();
        lab.connect("simulator", false).unwrap();
        let c = lab.connected().unwrap();
        let start = Instant::now();
        while !c.view().connected {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(10));
        }
        (lab, c)
    }
    fn review() -> Review {
        Review {
            esc_model: "WANGCL 40A".into(),
            protocol: "PWM".into(),
            source: "assumption".into(),
            wiring_checked: true,
            outcome: "pass".into(),
            observations: "Simulation only; no physical observations.".into(),
            ..Default::default()
        }
    }
    #[test]
    fn diagnostic_records_follow_configuration_and_controller_identity() {
        let (lab, c) = simulation();
        let original = Config::default();
        assert!(lab
            .record_verification(original.clone(), review(), "signal".into())
            .is_err());
        lab.apply_review_settings(original.clone()).unwrap();
        let mut r = review();
        for kind in ["signal", "stop", "arming"] {
            r = lab
                .record_verification(original.clone(), r, kind.into())
                .unwrap();
        }
        assert_eq!(r.records.len(), 3);
        let edited = Config {
            arming_duration_ms: 5000,
            ..original.clone()
        };
        let remaining = lab.review_evidence(&edited, r.clone());
        assert!(remaining.signal_verified && remaining.stop_verified && !remaining.arming_verified);
        assert!(lab.review_evidence(&original, remaining).arming_verified);
        let mut replacement = c.view();
        replacement.device.as_mut().unwrap().git_commit = "different-firmware".into();
        let stale = applicable_review(&replacement, &original, r.clone());
        assert!(!stale.signal_verified && !stale.stop_verified && !stale.arming_verified);
        replacement = c.view();
        replacement.simulated = false;
        let physical = applicable_review(&replacement, &original, r);
        assert!(!physical.signal_verified && !physical.stop_verified && !physical.arming_verified);
        lab.disconnect().unwrap();
    }
    #[test]
    fn draft_validation_uses_firmware_ranges() {
        let (lab, _) = simulation();
        let mut config = Config {
            test_max: 1200,
            ..Default::default()
        };
        assert!(!lab.inspect_settings(config.clone(), false).unwrap().valid);
        assert!(lab.inspect_settings(config.clone(), true).unwrap().valid);
        config.frequency = 0;
        assert!(!lab.inspect_settings(config, true).unwrap().valid);
        lab.disconnect().unwrap();
    }
    #[test]
    fn verification_dependencies_preserve_unaffected_evidence() {
        let old = Config::default();
        let mut new = old.clone();
        new.arming_duration_ms = 5000;
        let review = Review {
            signal_verified: true,
            stop_verified: true,
            arming_verified: true,
            ..Default::default()
        };
        let retained = retained_review(&old, &new, review.clone());
        assert!(retained.signal_verified && retained.stop_verified && !retained.arming_verified);
        new.frequency = 60;
        let retained = retained_review(&old, &new, review);
        assert!(!retained.signal_verified && !retained.stop_verified && !retained.arming_verified);
    }
    #[test]
    fn restart_restores_verified_profile_but_never_control() {
        let (lab, _) = simulation();
        lab.apply_review_settings(Config::default()).unwrap();
        lab.save_review("persistent".into(), Config::default(), review())
            .unwrap();
        let root = lab.store.root.clone();
        lab.disconnect().unwrap();
        let returning = Laboratory::new(root).unwrap();
        returning.restore_startup(false).unwrap();
        let start = Instant::now();
        while !returning.view().unwrap().workflow.run_available {
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(20));
        }
        let snapshot = returning.view().unwrap();
        assert_eq!(snapshot.workflow.step, Step::Run);
        assert!(!snapshot.device.telemetry.as_ref().unwrap().signal);
        assert_eq!(snapshot.device.telemetry.unwrap().state, State::Disarmed);
        returning.disconnect().unwrap();
    }
    #[test]
    fn changed_firmware_and_incomplete_draft_require_configuration() {
        let (lab, _) = simulation();
        lab.apply_review_settings(Config::default()).unwrap();
        lab.save_review("persistent".into(), Config::default(), review())
            .unwrap();
        let mut p = lab.store.current_profiles().unwrap().pop().unwrap();
        p.binding = Some("another-firmware".into());
        lab.store.save_profile(p).unwrap();
        lab.invalidate_review();
        lab.restore_profile("persistent").unwrap();
        assert!(!lab.view().unwrap().workflow.run_available);
        assert!(lab
            .view()
            .unwrap()
            .workflow
            .issues
            .join(" ")
            .contains("firmware changed"));
        lab.save_draft("draft".into(), Config::default(), Review::default())
            .unwrap();
        lab.restore_profile("draft").unwrap();
        assert!(!lab.view().unwrap().workflow.run_available);
        assert!(lab
            .view()
            .unwrap()
            .workflow
            .issues
            .join(" ")
            .contains("draft"));
        lab.disconnect().unwrap();
    }
    #[test]
    fn navigation_and_simulator_prerequisites() {
        let (lab, c) = simulation();
        assert!(lab.navigate(Step::Run).is_err());
        lab.navigate(Step::Configure).unwrap();
        let config = Config::default();
        lab.apply_review_settings(config.clone()).unwrap();
        lab.save_review("Simulated motor".into(), config, review())
            .unwrap();
        lab.navigate(Step::Run).unwrap();
        assert!(lab.control(Control::Enable, false).is_err());
        lab.control(Control::Enable, true).unwrap();
        assert!(lab
            .control(Control::SetCommand { percent: 101 }, true)
            .is_err());
        lab.disconnect().unwrap();
        assert!(!lab.view().unwrap().workflow.run_available);
        c.disconnect();
    }
    #[test]
    fn simulated_evidence_cannot_unlock_physical_run() {
        let mut r = review();
        r.simulated = true;
        assert!(!r.issues(false).is_empty());
        r.source = "manufacturer".into();
        r.reference = "manual".into();
        r.signal_verified = true;
        r.stop_verified = true;
        r.arming_verified = true;
        assert!(!r.issues(false).is_empty());
        r.simulated = false;
        assert!(r.issues(false).is_empty());
    }
    #[test]
    fn reconnect_and_setting_changes_invalidate_review() {
        let (lab, _) = simulation();
        let config = Config::default();
        lab.apply_review_settings(config.clone()).unwrap();
        lab.save_review("test".into(), config.clone(), review())
            .unwrap();
        let mut changed = config;
        changed.frequency = 60;
        lab.apply_review_settings(changed).unwrap();
        assert!(!lab.view().unwrap().workflow.configure_complete);
        lab.disconnect().unwrap();
        lab.connect("simulator", false).unwrap();
        assert!(lab.workflow.lock().unwrap().approval.is_none());
        lab.disconnect().unwrap();
    }
    #[test]
    fn reverting_settings_or_reusing_a_port_cannot_restore_approval() {
        let (lab, c) = simulation();
        let config = Config::default();
        lab.apply_review_settings(config.clone()).unwrap();
        lab.save_review("Reviewed".into(), config, review())
            .unwrap();
        let old = c.view();
        let mut replacement = old.clone();
        replacement.device.as_mut().unwrap().device_id = Some("different-controller".into());
        assert!(
            !lab.workflow
                .lock()
                .unwrap()
                .status(&replacement)
                .configure_complete
        );
        assert!(!lab.workflow.lock().unwrap().status(&old).configure_complete);
        lab.save_review(
            "Reviewed again".into(),
            old.telemetry.unwrap().config,
            review(),
        )
        .unwrap();
        for frequency in [60, 50] {
            c.operation(Operation::Esc(Command::Freq(frequency)), false)
                .unwrap();
            let start = Instant::now();
            while c.view().telemetry.as_ref().unwrap().config.frequency != frequency {
                assert!(start.elapsed() < Duration::from_secs(2));
                thread::sleep(Duration::from_millis(10));
            }
            assert!(!lab.view().unwrap().workflow.configure_complete);
        }
        lab.disconnect().unwrap();
    }
}
