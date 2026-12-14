use anyhow::{anyhow, Result};
use esc_core::{config::pulse_to_duty, Esc};
use esp_idf_hal::{
    gpio::Gpio25,
    ledc::{self, LedcDriver, LedcTimerDriver, Resolution, CHANNEL0, TIMER0},
    prelude::*,
};

pub struct Pwm {
    channel: LedcDriver<'static>,
    timer: LedcTimerDriver<'static, TIMER0>,
    frequency: u32,
    applied: Option<(bool, u32)>,
}
impl Pwm {
    pub fn new(timer: TIMER0, channel: CHANNEL0, pin: Gpio25) -> Result<Self> {
        let timer = LedcTimerDriver::new(
            timer,
            &ledc::config::TimerConfig::new()
                .frequency(50.Hz())
                .resolution(Resolution::Bits16),
        )?;
        let mut channel = LedcDriver::new(channel, &timer, pin)?;
        channel.disable()?;
        Ok(Self {
            channel,
            timer,
            frequency: 50,
            applied: None,
        })
    }
    pub fn disable(&mut self) -> Result<()> {
        self.channel.disable()?;
        self.applied = None;
        Ok(())
    }
    pub fn restore_off(&mut self, hz: u32) -> Result<()> {
        self.disable()?;
        if self.frequency != hz {
            self.timer.set_frequency(hz.Hz())?;
            self.frequency = hz;
        }
        Ok(())
    }
    pub fn isolated_point(&mut self, point: esc_core::pwm_test::TestPoint) -> Result<()> {
        anyhow::ensure!(
            esc_core::pwm_test::POINTS.contains(&point),
            "Unsupported isolated test vector"
        );
        self.restore_off(point.frequency_hz)?;
        self.channel.set_duty(
            pulse_to_duty(point.pulse_us, point.frequency_hz, 16).map_err(|e| anyhow!(e))?,
        )?;
        self.applied = Some((true, point.pulse_us));
        Ok(())
    }
    pub fn apply(&mut self, esc: &Esc) -> Result<()> {
        if self.frequency != esc.config().frequency {
            // Core permits this only when disarmed and signal off; force low before changing timer.
            self.disable()?;
            self.timer.set_frequency(esc.config().frequency.Hz())?;
            self.frequency = esc.config().frequency;
        }
        let output = (esc.signal(), esc.pulse());
        if self.applied != Some(output) {
            if output.0 {
                let duty = pulse_to_duty(output.1, self.frequency, 16).map_err(|e| anyhow!(e))?;
                self.channel.set_duty(duty)?;
            } else {
                self.channel.disable()?;
            }
            self.applied = Some(output);
        }
        Ok(())
    }
    #[allow(unsafe_code)]
    pub fn readback(&self) -> esc_protocol::PeripheralStatus {
        // ESP-IDF 5.3.3 ledc.h: these getters read the owned low-speed timer/channel.
        let hz = unsafe {
            esp_idf_sys::ledc_get_freq(
                esp_idf_sys::ledc_mode_t_LEDC_LOW_SPEED_MODE,
                self.timer.timer(),
            )
        };
        let duty = unsafe {
            esp_idf_sys::ledc_get_duty(
                esp_idf_sys::ledc_mode_t_LEDC_LOW_SPEED_MODE,
                self.channel.channel(),
            )
        };
        let expected = self.duty();
        esc_protocol::PeripheralStatus {
            source: "LEDC low-speed frequency/duty readback; pin/resolution configured, not electrical measurement".into(),
            pin: 25,
            resolution_bits: 16,
            requested_hz: self.frequency,
            readback_hz: hz,
            readback_duty: duty,
            expected_duty: expected,
            consistent: hz.abs_diff(self.frequency) <= 1 && duty == expected,
        }
    }
    pub fn duty(&self) -> u32 {
        match self.applied {
            Some((true, us)) => pulse_to_duty(us, self.frequency, 16).unwrap_or(0),
            _ => 0,
        }
    }
    pub fn frequency(&self) -> u32 {
        self.frequency
    }
}
