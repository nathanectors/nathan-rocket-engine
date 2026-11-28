mod console;
mod identity;
mod pwm;
use anyhow::Result;
use esc_core::command::Command;
use esc_protocol::{Capabilities, Device, ErrorCode};
use esp_idf_hal::{delay::FreeRtos, peripherals::Peripherals};
use esp_idf_svc::timer::EspTaskTimerService;

fn main() -> Result<()> {
    esp_idf_sys::link_patches();
    let p = Peripherals::take()?;
    // Configure LEDC at zero duty before taking over the serial console.
    let mut pwm = pwm::Pwm::new(p.ledc.timer0, p.ledc.channel0, p.pins.gpio25)?;
    let mut console = console::Console::new(p.uart0, p.pins.gpio1, p.pins.gpio3)?;
    let clock = EspTaskTimerService::new()?;
    let mut capabilities =
        Capabilities::new(false, env!("ESC_BUILD_TIMESTAMP"), env!("ESC_GIT_COMMIT"));
    capabilities.device_id = identity::factory_id();
    let mut device = Device::new(capabilities);
    let mut json_mode = false;
    console.report(clock.now().as_millis() as u64,&device.esc,&pwm,
        "ESC laboratory: signal OFF. Select SET MODE then ARM. Defaults are hypotheses. Physical battery disconnect is the independent emergency stop. HELP");
    let mut report_at = 0;
    loop {
        let now = clock.now().as_millis() as u64;
        device.esc.tick(now);
        if pwm.apply(&device.esc).is_err() {
            device.esc.fault();
            let _ = pwm.disable();
            // Output failure is latched until an explicit DISARM. Never auto-rearm.
        }
        // Bound RX work even under continuous serial input. No blocking reads or writes.
        for _ in 0..128 {
            match console.read_byte() {
                Ok(Some(line)) => {
                    let now = clock.now().as_millis() as u64;
                    if line.as_ref().is_ok_and(|s| s.trim_start().starts_with('{')) {
                        json_mode = true;
                        let mut response = device.line(line.as_ref().unwrap(), now);
                        if pwm.apply(&device.esc).is_err() {
                            device.esc.fault();
                            let _ = pwm.disable();
                            response = device.response(
                                response.id,
                                now,
                                Err((
                                    ErrorCode::HardwareFault,
                                    "LEDC update failed; disconnect battery".into(),
                                )),
                                false,
                            );
                        }
                        console.json(&response);
                    } else {
                        let result = line
                            .and_then(|s| Command::parse(&s))
                            .and_then(|cmd| device.esc.execute(cmd, now));
                        if pwm.apply(&device.esc).is_err() {
                            device.esc.fault();
                            let _ = pwm.disable();
                        }
                        if json_mode {
                            console.json(
                                &device.response(
                                    None,
                                    now,
                                    result
                                        .map(str::to_owned)
                                        .map_err(|e| (ErrorCode::InvalidCommand, e.into())),
                                    false,
                                ),
                            );
                        } else {
                            console.report(now, &device.esc, &pwm, result.unwrap_or_else(|e| e));
                        }
                    }
                }
                Ok(None) => (),
                Err(_) => {
                    device.esc.fault();
                    let _ = pwm.disable();
                    break;
                }
            }
        }
        let now = clock.now().as_millis() as u64;
        if now >= report_at {
            if json_mode {
                console.json(&device.tick(now));
            } else {
                console.report(now, &device.esc, &pwm, "STATUS");
            }
            report_at = now + if json_mode { 200 } else { 1000 };
        }
        if console.flush_nonblocking().is_err() {
            device.esc.fault();
            let _ = pwm.disable();
        }
        FreeRtos::delay_ms(5);
    }
}
