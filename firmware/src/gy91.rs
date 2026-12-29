//! Bounded optional sensor observer. Never owns PWM or establishes arming evidence.
use esc_protocol::{decode_gy91_motion, Gy91Chip, Gy91Probe};
use esp_idf_hal::{delay::TickType, i2c::I2cDriver};
const IO_TIMEOUT: u32 = TickType::new_millis(10).ticks();
const MOTION_ID_REGISTER: u8 = 0x75;
const TARGETS: [(u8, u8); 4] = [
    (0x68, MOTION_ID_REGISTER),
    (0x69, MOTION_ID_REGISTER),
    (0x76, 0xd0),
    (0x77, 0xd0),
];
fn motion_chip(id: u8) -> Option<&'static str> {
    match id {
        0x70 => Some("MPU-6500"),
        0x71 => Some("MPU-9250"),
        0x73 => Some("MPU-9255"),
        _ => None,
    }
}
// Wake, enable all axes, select ±250 °/s and ±2 g, enable DLPF and raw data-ready status.
const CONFIG: [[u8; 2]; 7] = [
    [0x6b, 0x01],
    [0x6c, 0x00],
    [0x1b, 0x00],
    [0x1c, 0x00],
    [0x1a, 0x03],
    [0x1d, 0x03],
    [0x38, 0x01],
];
pub struct Probe {
    extras: Extras,
    bus: Result<I2cDriver<'static>, String>,
    pub report: Option<Gy91Probe>,
    last_heartbeat: u64,
    next_read: u64,
    config_step: usize,
    ready: bool,
    ready_deadline: u64,
}
impl Probe {
    pub fn new(bus: Result<I2cDriver<'static>, String>) -> Self {
        Self {
            extras: Extras::default(),
            bus,
            report: None,
            last_heartbeat: 0,
            next_read: 0,
            config_step: 0,
            ready: false,
            ready_deadline: 0,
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
        self.extras = Extras::default();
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
            let (address, register) = TARGETS[report.results.len()];
            let mut id = [0];
            let result = bus.write_read(address, &[register], &mut id, IO_TIMEOUT);
            report.results.push(Gy91Chip {
                address,
                register,
                chip_id: result.as_ref().ok().map(|_| id[0]),
                recognized: result.is_ok()
                    && if register == MOTION_ID_REGISTER {
                        motion_chip(id[0]).is_some()
                    } else {
                        id[0] == 0x58
                    },
                error: result.err().map(|e| e.to_string()),
            });
            report.timestamp_ms = now;
            if report.results.len() == TARGETS.len() {
                report.active = false;
                report.message = "Chip check complete. Missing responses are inconclusive: check NCS/CSB → 3V3, power, SDA/SCL and pull-ups.".into();
            }
            return;
        }
        if !report.listening {
            return;
        }
        let Some((address, model)) = report.results.iter().find_map(|chip| {
            if chip.register != MOTION_ID_REGISTER {
                return None;
            }
            motion_chip(chip.chip_id?).map(|model| (chip.address, model))
        }) else {
            report.listening = false;
            report.message = if report
                .results
                .iter()
                .any(|chip| chip.register == MOTION_ID_REGISTER && chip.chip_id.is_some())
            {
                "The motion chip responded with an unsupported ID. See the chip identification results."
            } else {
                "No motion-chip reply at 0x68 or 0x69. Check NCS → 3V3, power, ground and SDA/SCL."
            }
            .into();
            return;
        };
        if now < self.next_read {
            self.extras.tick(bus, report, address, now);
            return;
        }
        let result = if self.config_step < CONFIG.len() {
            bus.write(address, &CONFIG[self.config_step], IO_TIMEOUT)
                .map(|_| {
                    self.config_step += 1;
                    // Wait for sensor startup without delaying serial/STOP handling.
                    self.next_read = now + 100;
                    self.ready_deadline = self.next_read + 1000;
                    report.message = format!("Configuring {model} and waiting for motion data…");
                })
        } else if !self.ready {
            if now >= self.ready_deadline {
                report.listening = false;
                report.message = format!("{model} responded but did not signal data ready within 1 second. Observation stopped.");
                return;
            }
            let mut status = [0];
            bus.write_read(address, &[0x3a], &mut status, IO_TIMEOUT)
                .map(|_| {
                    self.ready = status[0] & 1 != 0;
                    self.next_read = now + if self.ready { 0 } else { 10 };
                })
        } else {
            let mut bytes = [0; 14];
            bus.write_read(address, &[0x3b], &mut bytes, IO_TIMEOUT)
                .map(|_| {
                    report.motion = Some(decode_gy91_motion(&bytes, now));
                    report.timestamp_ms = now;
                    report.message =
                        format!("Live {model} readings · uncalibrated · gravity included.");
                    self.ready = false;
                    self.next_read = now + 100;
                    self.ready_deadline = self.next_read + 1000;
                })
        };
        if let Err(error) = result {
            report.listening = false;
            report.message = format!("Sensor read/configuration failed: {error}. Observation stopped; earlier readings are historical. Check NCS/CSB and wiring.");
        }
    }
}

// Run only in the gap between motion samples. Each step makes at most one
// transaction. Forced/single conversions return to sleep without a stop write.
#[derive(Default)]
struct Extras {
    step: Step,
    bmp: Option<u8>,
    trim: [u8; 24],
    asa: [u8; 3],
    due: u64,
    compass: bool,
}
#[derive(Default)]
enum Step {
    #[default]
    Init,
    Bypass,
    Identify,
    PowerDown,
    FuseMode,
    Sensitivity,
    ExitFuse,
    PressureStart,
    MagneticStart,
    PressureRead,
    MagneticRead,
}
impl Extras {
    fn tick(&mut self, bus: &mut I2cDriver<'static>, report: &mut Gy91Probe, mpu: u8, now: u64) {
        use esc_protocol::environment::{magnetic, pressure};
        use Step::*;
        if now < self.due {
            return;
        }
        let Some(motion) = &report.motion else { return };
        let env = report.environment.get_or_insert_default();
        const AK: u8 = 0x0c;
        self.due = now + 2;
        self.step = match self.step {
            Init => {
                self.bmp = report
                    .results
                    .iter()
                    .find(|c| c.register == 0xd0 && c.recognized)
                    .map(|c| c.address);
                if let Some(addr) = self.bmp {
                    if bus
                        .write_read(addr, &[0x88], &mut self.trim, IO_TIMEOUT)
                        .is_err()
                    {
                        self.bmp = None;
                    }
                }
                env.compass_status = Some("MPU bypass setup failed".into());
                Bypass
            }
            Bypass => {
                if bus.write(mpu, &[0x37, 2], IO_TIMEOUT).is_ok() {
                    env.compass_status = Some("Checking AK8963 at 0x0C".into());
                    Identify
                } else {
                    PressureStart
                }
            }
            Identify => {
                let mut id = [0];
                match bus.write_read(AK, &[0], &mut id, IO_TIMEOUT) {
                    Ok(()) if id == [0x48] => {
                        env.compass_status =
                            Some("AK8963 detected · mode or sensitivity setup incomplete".into());
                        PowerDown
                    }
                    result => {
                        env.compass_status = Some(match result {
                            Ok(()) => {
                                format!("Unexpected ID 0x{:02X} at 0x0C (expected 0x48)", id[0])
                            }
                            Err(e) => format!("No AK8963 reply at 0x0C ({e})"),
                        });
                        PressureStart
                    }
                }
            }
            PowerDown => {
                if bus.write(AK, &[0x0a, 0], IO_TIMEOUT).is_ok() {
                    FuseMode
                } else {
                    PressureStart
                }
            }
            FuseMode => {
                if bus.write(AK, &[0x0a, 15], IO_TIMEOUT).is_ok() {
                    Sensitivity
                } else {
                    PressureStart
                }
            }
            Sensitivity => {
                self.compass = bus
                    .write_read(AK, &[0x10], &mut self.asa, IO_TIMEOUT)
                    .is_ok();
                ExitFuse
            }
            ExitFuse => {
                self.compass &= bus.write(AK, &[0x0a, 0], IO_TIMEOUT).is_ok();
                PressureStart
            }
            PressureStart => {
                if let Some(addr) = self.bmp {
                    if bus.write(addr, &[0xf4, 0x2d], IO_TIMEOUT).is_err() {
                        self.bmp = None;
                        env.pressure_hpa = None;
                        env.pressure_altitude_m = None;
                    }
                }
                MagneticStart
            }
            MagneticStart => {
                if self.compass && bus.write(AK, &[0x0a, 0x11], IO_TIMEOUT).is_err() {
                    env.compass_status = Some("AK8963 conversion request failed".into());
                    self.compass = false;
                    env.heading_deg = None;
                    env.magnetic_ut = None;
                }
                self.due = now + 25;
                PressureRead
            }
            PressureRead => {
                if let Some(addr) = self.bmp {
                    let mut data = [0; 6];
                    let sample = bus
                        .write_read(addr, &[0xf7], &mut data, IO_TIMEOUT)
                        .ok()
                        .and_then(|_| pressure(&self.trim, &data));
                    env.pressure_hpa = sample.map(|v| v.0);
                    env.pressure_altitude_m = sample.map(|v| v.1);
                }
                MagneticRead
            }
            MagneticRead => {
                if self.compass {
                    let mut data = [0; 8];
                    let result = bus.write_read(AK, &[2], &mut data, IO_TIMEOUT);
                    let sample = result
                        .as_ref()
                        .ok()
                        .and_then(|_| magnetic(self.asa, data, motion.acceleration_g));
                    env.compass_status = if sample.is_some() {
                        None
                    } else {
                        Some(match result {
                            Err(e) => format!("AK8963 read failed ({e})"),
                            Ok(()) if self.asa.iter().any(|&v| v == 0 || v == 255) => {
                                "AK8963 invalid factory sensitivity".into()
                            }
                            Ok(()) => format!(
                                "AK8963 invalid sample · ST1 0x{:02X}, ST2 0x{:02X}",
                                data[0], data[7]
                            ),
                        })
                    };
                    env.magnetic_ut = sample.map(|v| v.0);
                    env.heading_deg = sample.and_then(|v| v.1);
                }
                self.due = now + 150;
                PressureStart
            }
        };
    }
}
