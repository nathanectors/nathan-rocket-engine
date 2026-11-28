use crate::config::Config;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Configure {
        config: Config,
    },
    EnablePwm,
    DisablePwm,
    SetPulse {
        us: u32,
    },
    Wait {
        ms: u64,
    },
    Confirm {
        prompt: String,
        #[serde(default)]
        confirm_armed: bool,
    },
    Observe {
        prompt: String,
    },
    Ramp {
        target_us: u32,
        duration_ms: u32,
    },
    Stop,
    Disarm,
    Calibrate,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    pub name: String,
    pub objective: String,
    pub preconditions: Vec<String>,
    pub expected: String,
    pub steps: Vec<Step>,
}
impl Experiment {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.len() > 120
            || self.objective.len() > 2000
            || self.expected.len() > 2000
            || self.preconditions.len() > 20
            || self.preconditions.iter().any(|s| s.len() > 2000)
            || self.steps.is_empty()
            || self.steps.len() > 64
        {
            bail!("Experiment requires a name and 1..64 bounded steps");
        }
        let mut total = 0;
        let mut config: Option<&Config> = None;
        for step in &self.steps {
            match step {
                Step::Configure { config: next } => {
                    next.validate().map_err(anyhow::Error::msg)?;
                    config = Some(next);
                }
                Step::SetPulse { us } if !(500..=2500).contains(us) => {
                    bail!("Pulse out of absolute bounds")
                }
                Step::Ramp {
                    target_us,
                    duration_ms,
                } if !(500..=2500).contains(target_us) || !(1..=60000).contains(duration_ms) => {
                    bail!("Invalid ramp")
                }
                Step::Wait { ms } => {
                    if *ms > 60000 {
                        bail!("Wait exceeds 60 seconds");
                    }
                    total += ms;
                }
                Step::Confirm { prompt, .. } | Step::Observe { prompt } if prompt.len() > 2000 => {
                    bail!("Prompt too long")
                }
                _ => (),
            }
            let pulse = match step {
                Step::SetPulse { us } => Some(*us),
                Step::Ramp { target_us, .. } => Some(*target_us),
                _ => None,
            };
            if let (Some(config), Some(pulse)) = (config, pulse) {
                if pulse < config.test_min || pulse > config.test_max {
                    bail!("Experiment pulse outside its configured restricted range");
                }
            }
        }
        if total > 600000 {
            bail!("Total wait exceeds ten minutes");
        }
        Ok(())
    }
}
