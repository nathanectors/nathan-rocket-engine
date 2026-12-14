use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Unidirectional,
    Bidirectional,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub min: u32,
    pub max: u32,
    pub neutral: u32,
    pub frequency: u32,
    pub mode: Mode,
    pub selected: bool,
    pub test_min: u32,
    pub test_max: u32,
    pub heartbeat_ms: u64,
    pub output_pin: u8,
    pub arming_pulse: Option<u32>,
    pub arming_duration_ms: u64,
    pub ramp_duration_ms: u32,
    pub ramp_step_us: u32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            min: 1000,
            max: 2000,
            neutral: 1500,
            frequency: 50,
            mode: Mode::Unidirectional,
            selected: false,
            test_min: 1000,
            test_max: 1100,
            heartbeat_ms: 3000,
            output_pin: 25,
            arming_pulse: None,
            arming_duration_ms: crate::safety::ARM_DWELL_MS,
            ramp_duration_ms: 1000,
            ramp_step_us: 1,
        }
    }
}
impl Config {
    pub fn stop(&self) -> u32 {
        match self.mode {
            Mode::Unidirectional => self.min,
            Mode::Bidirectional => self.neutral,
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.min < 500 || self.max > 2500 || self.min >= self.neutral || self.neutral >= self.max
        {
            return Err("require 500 <= MIN < NEUTRAL < MAX <= 2500");
        }
        if !(40..=400).contains(&self.frequency)
            || self.max as u64 * self.frequency as u64 >= 1_000_000
        {
            return Err("invalid frequency/pulse period");
        }
        if self.test_min < self.min
            || self.test_max > self.max
            || self.test_min > self.stop()
            || self.test_max < self.stop()
        {
            return Err("test range must contain stop and lie within MIN/MAX");
        }
        if !(500..=60000).contains(&self.heartbeat_ms) {
            return Err("heartbeat must be 500..60000 ms");
        }
        if self.output_pin != 25 {
            return Err("this hardware build supports GPIO25 only");
        }
        if !(100..=60000).contains(&self.arming_duration_ms)
            || !(1..=60000).contains(&self.ramp_duration_ms)
            || !(1..=100).contains(&self.ramp_step_us)
        {
            return Err("invalid arming duration or ramp parameters");
        }
        if let Some(pulse) = self.arming_pulse {
            if pulse < self.test_min || pulse > self.test_max {
                return Err("arming pulse must lie in restricted range");
            }
        }
        Ok(())
    }
}
/// LEDC counts a period using 2^bits ticks, not max_duty ticks.
pub fn pulse_to_duty(us: u32, hz: u32, bits: u8) -> Result<u32, &'static str> {
    if !(1..=20).contains(&bits) || hz == 0 || us as u64 * hz as u64 >= 1_000_000 {
        return Err("invalid PWM geometry");
    }
    let ticks = 1u64 << bits;
    let duty = (us as u64 * hz as u64 * ticks + 500_000) / 1_000_000;
    if duty >= ticks {
        return Err("rounded pulse exceeds representable duty");
    }
    Ok(duty as u32)
}

pub const PWM_PIN: u8 = 25;
pub const PWM_BITS: u8 = 16;
pub fn pwm_geometry(config: &Config, signal: bool, pulse: u32) -> Result<(u32, u32), &'static str> {
    config.validate()?;
    Ok((
        1_000_000 / config.frequency,
        if signal {
            pulse_to_duty(pulse, config.frequency, PWM_BITS)?
        } else {
            0
        },
    ))
}
#[cfg(test)]
mod pwm_audit_tests {
    use super::*;
    #[test]
    fn timer_frequency_rounding_pin_and_off_geometry() {
        for hz in [40, 50, 60, 100, 400] {
            let c = Config {
                frequency: hz,
                ..Default::default()
            };
            for us in [500, 1000, 1500, 2000] {
                let (period, duty) = pwm_geometry(&c, true, us).unwrap();
                assert_eq!(period, 1_000_000 / hz);
                let reconstructed =
                    duty as f64 / (1u32 << PWM_BITS) as f64 * 1_000_000. / hz as f64;
                assert!(
                    (reconstructed - us as f64).abs()
                        <= 0.5 * 1_000_000. / hz as f64 / (1u32 << PWM_BITS) as f64 + 1e-6
                );
                assert_eq!(pwm_geometry(&c, false, us).unwrap().1, 0);
            }
        }
        assert_eq!(PWM_PIN, 25);
        assert_eq!(pulse_to_duty(1000, 50, 16).unwrap(), 3277);
        assert!(pwm_geometry(
            &Config {
                output_pin: 26,
                ..Default::default()
            },
            true,
            1000
        )
        .is_err());
    }
}
