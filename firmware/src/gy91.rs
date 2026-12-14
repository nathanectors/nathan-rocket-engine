//! Bounded optional sensor observer. Never owns PWM or establishes arming evidence.
use esc_protocol::{decode_gy91_motion, Gy91Chip, Gy91Probe};
use esp_idf_hal::{delay::TickType, i2c::I2cDriver};
const IO_TIMEOUT: u32 = TickType::new_millis(10).ticks();
const TARGETS: [(u8, u8, u8); 4] = [
    (0x68, 0x75, 0x71),
    (0x69, 0x75, 0x71),
    (0x76, 0xd0, 0x58),
    (0x77, 0xd0, 0x58),
];
// Wake, enable all axes, select ±250 °/s and ±2 g, enable DLPF.
const CONFIG: [[u8; 2]; 6] = [
    [0x6b, 0x01],
    [0x6c, 0x00],
    [0x1b, 0x00],
    [0x1c, 0x00],
    [0x1a, 0x03],
    [0x1d, 0x03],
];
pub struct Probe {
    bus: Result<I2cDriver<'static>, String>,
    pub report: Option<Gy91Probe>,
    last_heartbeat: u64,
    next_read: u64,
    config_step: usize,
    ready: bool,
}
impl Probe {
    pub fn new(bus: Result<I2cDriver<'static>, String>) -> Self {
        Self {
            bus,
            report: None,
            last_heartbeat: 0,
            next_read: 0,
            config_step: 0,
            ready: false,
        }
    }
    pub fn start(&mut self, now: u64, listening: bool) -> Result<(), &'static str> {
        if self
            .report
            .as_ref()
            .is_some_and(|p| p.active || p.listening)
        {
            return Err("Sensor check already running");
        }
        self.last_heartbeat = now;
        self.config_step = 0;
        self.ready = false;
        self.next_read = now;
        self.report = Some(Gy91Probe {
            timestamp_ms: now,
            active: true,
            listening,
            message: "Checking sensor chip IDs…".into(),
            ..Default::default()
        });
        Ok(())
    }
    pub fn heartbeat(&mut self, now: u64) {
        self.last_heartbeat = now;
    }
    pub fn cancel(&mut self) {
        self.finish("Observation stopped; displayed readings are historical");
    }
    fn finish(&mut self, message: &str) {
        if let Some(report) = self.report.as_mut().filter(|p| p.active || p.listening) {
            report.active = false;
            report.listening = false;
            report.message = message.into();
        }
    }
    /// One transaction bounded to 10 ms (rounded to RTOS ticks) per loop after serial/STOP handling; no BLOCK or sleeps.
    pub fn tick(&mut self, now: u64, safe: bool) {
        if !safe {
            self.cancel();
            return;
        }
        if now.saturating_sub(self.last_heartbeat) > 1500 {
            self.finish("Controller heartbeat lost; observation stopped without restarting");
            return;
        }
        let Some(report) = self.report.as_mut().filter(|p| p.active || p.listening) else {
            return;
        };
        let bus = match &mut self.bus {
            Ok(bus) => bus,
            Err(error) => {
                report.message = format!("I²C unavailable: {error}");
                report.active = false;
                report.listening = false;
                return;
            }
        };
        if report.active {
            let (address, register, expected) = TARGETS[report.results.len()];
            let mut id = [0];
            let result = bus.write_read(address, &[register], &mut id, IO_TIMEOUT);
            report.results.push(Gy91Chip {
                address,
                register,
                chip_id: result.as_ref().ok().map(|_| id[0]),
                recognized: result.is_ok() && id[0] == expected,
                error: result.err().map(|e| e.to_string()),
            });
            report.timestamp_ms = now;
            if report.results.len() == TARGETS.len() {
                report.active = false;
                report.message = "Chip check complete. Missing responses are inconclusive: check NCS/CSB → 3V3, power, SDA/SCL and pull-ups.".into();
            }
            return;
        }
        if !report.listening || now < self.next_read {
            return;
        }
        let Some(address) = report
            .results
            .iter()
            .find(|c| c.register == 0x75 && c.recognized)
            .map(|c| c.address)
        else {
            report.listening = false;
            report.message = "MPU9250 unavailable; no motion readings. Check NCS → 3V3 and wiring. Compass and pressure are not implemented yet.".into();
            return;
        };
        let result = if self.config_step < CONFIG.len() {
            bus.write(address, &CONFIG[self.config_step], IO_TIMEOUT)
                .map(|_| {
                    self.config_step += 1;
                    // Wait for sensor startup without delaying serial/STOP handling.
                    self.next_read = now + 100;
                })
        } else if !self.ready {
            let mut status = [0];
            bus.write_read(address, &[0x3a], &mut status, IO_TIMEOUT)
                .map(|_| {
                    self.ready = status[0] & 1 != 0;
                    self.next_read = now + if self.ready { 0 } else { 10 };
                })
        } else {
            let mut bytes = [0; 14];
            bus.write_read(address, &[0x3b], &mut bytes, IO_TIMEOUT).map(|_| {
                report.motion = Some(decode_gy91_motion(&bytes, now));
                report.timestamp_ms = now;
                report.message = "Live MPU9250 readings · uncalibrated · gravity included. Compass and pressure unavailable in this version.".into();
                self.ready = false;
                self.next_read = now + 100;
            })
        };
        if let Err(error) = result {
            report.listening = false;
            report.message = format!("Sensor read/configuration failed: {error}. Observation stopped; earlier readings are historical. Check NCS/CSB and wiring.");
        }
    }
}
