//! RC-style manual control. No diagnostic evidence or acoustic result grants output authority.
use crate::{
    device::Snapshot,
    laboratory::Laboratory,
    store::{timestamp, Profile},
};
use anyhow::{bail, Context, Result};
use esc_core::{command::Command, config::Config, State};
use esc_protocol::Operation;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Enable,
    ConfigureMotorRange,
    ConfirmArmed,
    Disable,
    Recover,
    SetThrottle { percent: u8 },
    SimulateCalibration,
}
pub fn compatible(s: &Snapshot) -> bool {
    s.connected
        && s.device.as_ref().is_some_and(|d| {
            d.protocol_version == esc_protocol::VERSION
                && d.chip == "esp32-xtensa"
                && d.simulated == s.simulated
                && d.pwm_pins.contains(&25)
                && d.resolution_bits >= 16
                && d.features.iter().any(|f| f == "operator-confirmation")
                && d.features.iter().any(|f| f == "ledc")
                && d.features.iter().any(|f| f == "watchdog")
        })
}
pub fn throttle_pulse(config: &Config, percent: u8) -> Result<u32> {
    config.validate().map_err(anyhow::Error::msg)?;
    if percent > 100 {
        bail!("Throttle must be between 0 and 100 percent");
    }
    let pulse = if config.mode == esc_core::config::Mode::Unidirectional {
        if config.min != 1000 {
            bail!("Motor controller requires a 1000 µs stop pulse");
        }
        if percent == 0 {
            1000
        } else {
            1216 + (36 * u32::from(percent - 1) + 49) / 99
        }
    } else {
        config.stop() + ((config.max - config.stop()) * u32::from(percent) + 50) / 100
    };
    if pulse < config.test_min || pulse > config.test_max {
        bail!("{percent}% requests {pulse} µs; firmware operating limits are {}–{} µs. Command was not sent. Change supported limits explicitly in Advanced setup; percentages are not clipped.",config.test_min,config.test_max);
    }
    Ok(pulse)
}
fn binding(s: &Snapshot) -> Option<String> {
    let d = s.device.as_ref()?;
    Some(format!(
        "transmitter-v1:{}:{}:{}:{}",
        d.device_id.as_ref()?,
        d.protocol_version,
        d.chip,
        d.simulated
    ))
}
impl Laboratory {
    pub fn transmitter_control(&self, action: Control, authorized: bool) -> Result<()> {
        let c = self.connected()?;
        let s = c.view();
        if !compatible(&s) {
            bail!("Connect compatible ESP32 firmware in Setup");
        }
        let t = s
            .telemetry
            .as_ref()
            .context("Waiting for controller status")?;
        if !authorized {
            bail!("Explicit operator authorization is required");
        }
        if matches!(action, Control::Recover) {
            if !matches!(t.state, State::EmergencyStop | State::Fault) {
                bail!("There is no STOP or fault latch to recover");
            }
            c.operation(Operation::Esc(Command::Disarm), false)?;
            return c.operation(Operation::Esc(Command::Signal(false)), false);
        }
        if matches!(t.state, State::EmergencyStop | State::Fault) {
            bail!(
                "STOP or fault is latched. Use explicit Recover; recovery leaves control disabled"
            );
        }
        if s.pwm_test.as_ref().is_some_and(|p| p.active) || s.experiment.active {
            bail!("Stop the active diagnostic before manual control");
        }
        match action {
            Control::ConfigureMotorRange => {
                if t.state != State::Disarmed || t.signal {
                    bail!("Disable control before applying the motor range");
                }
                let mut config = t.config.clone();
                config.mode = esc_core::config::Mode::Unidirectional;
                config.min = 1000;
                config.max = 2000;
                config.neutral = 1500;
                config.test_min = 1000;
                config.test_max = 1252;
                config.frequency = 50;
                config.arming_pulse = None;
                config.selected = true;
                c.operation(
                    Operation::Configure {
                        config,
                        confirm_extended_range: true,
                    },
                    true,
                )
            }
            Control::Disable => {
                c.operation(Operation::Esc(Command::Disarm), false)?;
                c.operation(Operation::Esc(Command::Signal(false)), false)
            }
            Control::Enable => {
                if self
                    .restoring_settings
                    .load(std::sync::atomic::Ordering::SeqCst)
                    != 0
                {
                    bail!("Wait for saved settings to finish restoring before enabling");
                }
                if t.state != State::Disarmed || t.signal {
                    bail!("Disable control before enabling a new arming session");
                }
                let mut config = t.config.clone();
                config.selected = true;
                let motor_range = config.mode == esc_core::config::Mode::Unidirectional;
                if motor_range {
                    if config.min != 1000 {
                        bail!("Apply the motor range in Setup to select the 1000 µs stop pulse");
                    }
                    config.max = config.max.max(1252);
                    config.test_min = 1000;
                    config.test_max = 1252;
                } else if s.simulated {
                    config.test_min = config.stop();
                    config.test_max = config.max;
                }
                // Explicit Enable consent includes this bounded session range;
                // connecting, recovering and restoring settings never grant it.
                let grant_range = motor_range || s.simulated;
                c.operation(
                    Operation::Configure {
                        config,
                        confirm_extended_range: grant_range,
                    },
                    grant_range,
                )?;
                c.operation(Operation::Esc(Command::Arm), true)
            }
            Control::ConfirmArmed => c.operation(Operation::Esc(Command::ConfirmArmed), true),
            Control::SetThrottle { percent } => {
                if !matches!(t.state, State::Ready | State::Running) || !t.signal {
                    bail!("Enable motor control and explicitly confirm physical arming before throttle");
                }
                let pulse = throttle_pulse(&t.config, percent)?;
                c.operation(Operation::Esc(Command::Pwm(pulse)), true)
            }
            Control::SimulateCalibration => {
                if !s.simulated {
                    bail!("Physical calibration is unavailable: no verified applicable WANGCL instructions are registered");
                }
                if t.state != State::Disarmed || t.signal {
                    bail!("Disable control before calibration practice");
                }
                let mut config = t.config.clone();
                config.selected = true;
                self.apply_settings(config, true)?;
                c.operation(Operation::Esc(Command::Calibrate), true)?;
                c.operation(Operation::Esc(Command::ConfirmCalibration), true)
            }
            Control::Recover => unreachable!(),
        }
    }
    pub fn transmitter_save(&self, name: String, config: Config) -> Result<()> {
        if name.trim().is_empty() || name.len() > 120 {
            bail!("Enter a settings name of 1–120 characters");
        }
        config.validate().map_err(anyhow::Error::msg)?;
        let s = self.connected()?.view();
        if !compatible(&s) {
            bail!("Connect before saving settings for this controller");
        }
        // Persist conservative settings only, never the simulator's full-range grant.
        let mut policy = esc_core::Esc::new();
        policy
            .execute(Command::Disarm, 0)
            .map_err(anyhow::Error::msg)?;
        policy
            .configure(config.clone(), false)
            .map_err(anyhow::Error::msg)?;
        self.store.save_profile(Profile{name:name.clone(),config,device:s.device.clone(),binding:binding(&s),modified_ms:timestamp(),notes:"Saved controller settings; ESC pulse meanings remain experimental assumptions. No armed state or live command saved.".into(),..Profile::default()})?;
        self.store.remember(&s.target, &name)?;
        Ok(())
    }
    pub fn transmitter_load(&self, name: &str) -> Result<Config> {
        let profile = self
            .store
            .current_profiles()?
            .into_iter()
            .find(|p| p.name == name)
            .context("Saved settings not found")?;
        let s = self.connected()?.view();
        let same_legacy_controller =
            s.device
                .as_ref()
                .zip(profile.device.as_ref())
                .is_some_and(|(current, saved)| {
                    current.device_id.is_some()
                        && current.device_id == saved.device_id
                        && current.chip == saved.chip
                        && current.protocol_version == saved.protocol_version
                        && current.simulated == saved.simulated
                });
        if !compatible(&s)
            || !(profile.binding.is_some() && profile.binding == binding(&s)
                || same_legacy_controller)
        {
            bail!("Saved settings belong to another controller or incompatible firmware. They were not applied");
        }
        self.apply_review_settings(profile.config.clone())?;
        self.store.remember(&s.target, name)?;
        Ok(profile.config)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percentages_use_full_configured_span_and_never_clip() {
        let c = Config::default();
        assert_eq!(throttle_pulse(&c, 0).unwrap(), 1000);
        assert!(throttle_pulse(&c, 1).is_err());
        assert!(throttle_pulse(&c, 10).is_err());
        assert!(throttle_pulse(&c, 25).is_err());
        assert!(throttle_pulse(&c, 101).is_err());
        let full = Config {
            test_max: 2000,
            ..c
        };
        assert_eq!(throttle_pulse(&full, 1).unwrap(), 1216);
        assert_eq!(throttle_pulse(&full, 100).unwrap(), 1252);
        let pulses: Vec<_> = (1..=100)
            .map(|p| throttle_pulse(&full, p).unwrap())
            .collect();
        assert!(pulses.windows(2).all(|p| p[0] <= p[1]));
        let bidi = Config {
            mode: esc_core::config::Mode::Bidirectional,
            test_min: 1450,
            test_max: 1550,
            ..full
        };
        assert_eq!(throttle_pulse(&bidi, 0).unwrap(), 1500);
        assert_eq!(throttle_pulse(&bidi, 10).unwrap(), 1550);
        assert!(throttle_pulse(&bidi, 25).is_err());
    }
    #[test]
    fn compatible_control_does_not_require_capture_firmware_or_a_questionnaire() {
        let mut s = Snapshot {
            connected: true,
            simulated: false,
            device: Some(esc_protocol::Capabilities::new(false, "test", "test")),
            ..Default::default()
        };
        assert!(compatible(&s));
        s.device.as_mut().unwrap().protocol_version = 99;
        assert!(!compatible(&s));
    }
    #[test]
    fn manual_control_preserves_arming_stop_and_restoration_safety() {
        use std::{
            thread,
            time::{Duration, Instant},
        };
        let dir = std::env::temp_dir().join(format!(
            "transmitter-{}-{}",
            std::process::id(),
            timestamp()
        ));
        let lab = Laboratory::new(dir).unwrap();
        lab.connect("simulator", false).unwrap();
        let c = lab.connected().unwrap();
        let wait = |p: fn(&Snapshot) -> bool| {
            let start = Instant::now();
            while !p(&c.view()) {
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(10));
            }
        };
        wait(|s| s.connected);
        let config = Config {
            arming_duration_ms: 100,
            ..Config::default()
        };
        lab.apply_review_settings(config.clone()).unwrap();
        lab.transmitter_save("My transmitter".into(), config)
            .unwrap();
        assert!(lab.transmitter_control(Control::Enable, false).is_err());
        lab.transmitter_control(Control::Enable, true).unwrap();
        wait(|s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::Arming)
        });
        assert_eq!(c.view().telemetry.as_ref().unwrap().config.test_max, 1252);
        assert!(lab
            .transmitter_control(Control::SetThrottle { percent: 100 }, true)
            .is_err()); // host rejects before enqueue; firmware also enforces the arming state
        thread::sleep(Duration::from_millis(150));
        assert_eq!(c.view().telemetry.unwrap().state, State::Arming);
        lab.transmitter_control(Control::ConfirmArmed, true)
            .unwrap();
        wait(|s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::Ready)
        });
        lab.transmitter_control(Control::SetThrottle { percent: 100 }, true)
            .unwrap();
        wait(|s| s.telemetry.as_ref().is_some_and(|t| t.pulse_us == 1252));
        lab.stop().unwrap();
        wait(|s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::EmergencyStop)
        });
        assert!(lab.transmitter_control(Control::Enable, true).is_err());
        lab.transmitter_control(Control::Recover, true).unwrap();
        wait(|s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::Disarmed && !t.signal)
        });
        lab.transmitter_load("My transmitter").unwrap();
        assert!(!c.view().telemetry.unwrap().signal);
        let mut legacy = lab
            .store
            .current_profiles()
            .unwrap()
            .into_iter()
            .find(|p| p.name == "My transmitter")
            .unwrap();
        legacy.name = "Legacy settings".into();
        legacy.binding = Some("previous-review-binding".into());
        lab.store.save_profile(legacy.clone()).unwrap();
        lab.transmitter_load("Legacy settings").unwrap();
        legacy.name = "Different controller".into();
        legacy.device.as_mut().unwrap().device_id = Some("another-board".into());
        lab.store.save_profile(legacy).unwrap();
        assert!(lab.transmitter_load("Different controller").is_err());
        assert!(!c.view().telemetry.unwrap().signal);
        lab.transmitter_load("My transmitter").unwrap();
        lab.disconnect().unwrap();
        lab.restore_startup(false).unwrap();
        let restored = lab.connected().unwrap();
        let start = Instant::now();
        while !restored.view().connected {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        let restoring_deadline = Instant::now();
        while lab.view().unwrap().restoring_settings {
            assert!(restoring_deadline.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            restored
                .view()
                .telemetry
                .as_ref()
                .unwrap()
                .config
                .arming_duration_ms,
            100
        );
        assert!(!restored.view().telemetry.unwrap().signal);
        lab.disconnect().unwrap();
    }
}
