mod capture;
mod console;
mod gy91;
mod identity;
mod pwm;
mod self_test;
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
    let mut self_test = match capture::Capture::new(p.pins.gpio32) {
        Ok(capture) => {
            capabilities
                .features
                .push(esc_core::pwm_test::FEATURE.into());
            Some(self_test::SelfTest::new(capture))
        }
        Err(error) => {
            capabilities.pwm_capture_error = Some(error.to_string());
            None
        }
    };
    capabilities
        .features
        .push(esc_protocol::GY91_FEATURE.into());
    let mut sensor = gy91::Probe::new(
        esp_idf_hal::i2c::I2cDriver::new(
            p.i2c0,
            p.pins.gpio21,
            p.pins.gpio22,
            &esp_idf_hal::i2c::config::Config::new().baudrate(esp_idf_hal::units::Hertz(100_000)),
        )
        .map_err(|e| e.to_string()),
    );
    let mut device = Device::new(capabilities);
    let mut json_mode = false;
    console.report(clock.now().as_millis() as u64,&device.esc,&pwm,
        "ESC laboratory: signal OFF. Select SET MODE then ARM. Defaults are hypotheses. Physical battery disconnect is the independent emergency stop. HELP");
    let mut report_at = 0;
    let mut sensor_report_at = 0;
    loop {
        let now = clock.now().as_millis() as u64;
        device.esc.tick(now);
        if self_test.as_ref().is_none_or(|test| !test.active()) && pwm.apply(&device.esc).is_err() {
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
                        let request =
                            serde_json::from_str::<esc_protocol::Request>(line.as_ref().unwrap())
                                .ok();
                        let mut response = if self_test.as_ref().is_some_and(|test| test.active())
                            && request.as_ref().is_some_and(|r| {
                                r.version == esc_protocol::VERSION
                                    && !matches!(
                                        r.command,
                                        esc_protocol::Operation::Esc(
                                            Command::Heartbeat
                                                | Command::Status
                                                | Command::Stop
                                                | Command::Disarm
                                                | Command::Signal(false)
                                        ) | esc_protocol::Operation::PwmSelfTestStatus { .. }
                                            | esc_protocol::Operation::Handshake
                                    )
                            }) {
                            device.response(
                                request.as_ref().map(|r| r.id),
                                now,
                                Err((
                                    ErrorCode::InvalidCommand,
                                    "Isolated self-test owns output; STOP remains available".into(),
                                )),
                                false,
                            )
                        } else {
                            device.line(line.as_ref().unwrap(), now)
                        };
                        if let Some(request) = &request {
                            if response.ok
                                && matches!(
                                    request.command,
                                    esc_protocol::Operation::Esc(Command::Heartbeat)
                                )
                            {
                                sensor.heartbeat(now);
                            }
                            if matches!(
                                request.command,
                                esc_protocol::Operation::Handshake
                                    | esc_protocol::Operation::Esc(
                                        Command::Stop | Command::Disarm | Command::Signal(false)
                                    )
                            ) {
                                sensor.cancel();
                            }
                            if matches!(
                                request.command,
                                esc_protocol::Operation::Gy91Listen { enabled: false }
                            ) {
                                sensor.cancel();
                            }
                            if response.ok
                                && matches!(
                                    request.command,
                                    esc_protocol::Operation::Gy91Probe
                                        | esc_protocol::Operation::Gy91Listen { enabled: true }
                                )
                            {
                                if let Err(error) = sensor.start(
                                    now,
                                    matches!(
                                        request.command,
                                        esc_protocol::Operation::Gy91Listen { enabled: true }
                                    ),
                                ) {
                                    response = device.response(
                                        Some(request.id),
                                        now,
                                        Err((ErrorCode::InvalidCommand, error.into())),
                                        false,
                                    );
                                }
                            }
                        }
                        if let Some(test) = self_test.as_mut() {
                            if let Some(request) = request {
                                match request.command {
                                    esc_protocol::Operation::PwmSelfTest { .. } if response.ok => {
                                        if let Err(error) =
                                            test.start(&mut pwm, &device.esc, request.id, now)
                                        {
                                            response = device.response(
                                                Some(request.id),
                                                now,
                                                Err((ErrorCode::HardwareFault, error.to_string())),
                                                false,
                                            );
                                        }
                                    }
                                    esc_protocol::Operation::Esc(Command::Heartbeat)
                                        if response.ok =>
                                    {
                                        test.heartbeat(now)
                                    }
                                    esc_protocol::Operation::Esc(
                                        Command::Stop | Command::Disarm | Command::Signal(false),
                                    )
                                    | esc_protocol::Operation::Handshake
                                        if test.active() =>
                                    {
                                        let _=test.cancel(&mut pwm,"Explicit STOP/disarm/handshake; test cancelled without restoring output");
                                    }
                                    esc_protocol::Operation::PwmSelfTestStatus { case_index } => {
                                        response.pwm_case = test
                                            .cases
                                            .get(case_index as usize)
                                            .filter(|_| {
                                                (case_index as usize)
                                                    < test
                                                        .progress
                                                        .as_ref()
                                                        .map(|p| p.completed)
                                                        .unwrap_or(0)
                                            })
                                            .cloned();
                                    }
                                    _ => {}
                                }
                            }
                            if !response.ok && test.active() {
                                let _ = test.cancel(
                                    &mut pwm,
                                    "Protocol error during self-test; isolated output disabled",
                                );
                            }
                            response.pwm_test = test.progress.clone();
                        }
                        if self_test.as_ref().is_none_or(|test| !test.active())
                            && pwm.apply(&device.esc).is_err()
                        {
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
                        response.telemetry = esc_protocol::telemetry(&device.esc, now, false);
                        response.telemetry.peripheral = Some(pwm.readback());
                        if let Some(test) = &self_test {
                            test.annotate(&mut response, &pwm);
                        }
                        console.json(&response);
                    } else {
                        sensor.cancel();
                        let result = line.and_then(|s| Command::parse(&s)).and_then(|cmd| {
                            if let Some(test) = self_test.as_mut().filter(|t| t.active()) {
                                if matches!(
                                    cmd,
                                    Command::Stop | Command::Disarm | Command::Signal(false)
                                ) {
                                    let _ = test.cancel(
                                        &mut pwm,
                                        "Explicit legacy stop; self-test cancelled",
                                    );
                                } else if matches!(cmd, Command::Heartbeat) {
                                    test.heartbeat(now);
                                } else if !matches!(cmd, Command::Status) {
                                    return Err("STOP isolated test before other commands");
                                }
                            }
                            device.esc.execute(cmd, now)
                        });
                        let hardware_failed = self_test.as_ref().is_none_or(|test| !test.active())
                            && pwm.apply(&device.esc).is_err();
                        if hardware_failed {
                            device.esc.fault();
                            let _ = pwm.disable();
                        }
                        let result = if hardware_failed {
                            Err("LEDC update failed; disconnect battery")
                        } else {
                            result
                        };
                        if json_mode {
                            let mut response = device.response(
                                None,
                                now,
                                result.map(str::to_owned).map_err(|e| {
                                    (
                                        if hardware_failed {
                                            ErrorCode::HardwareFault
                                        } else {
                                            ErrorCode::InvalidCommand
                                        },
                                        e.into(),
                                    )
                                }),
                                false,
                            );
                            response.telemetry.peripheral = Some(pwm.readback());
                            if let Some(test) = &self_test {
                                test.annotate(&mut response, &pwm);
                            }
                            console.json(&response);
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
        if let Some(test) = self_test.as_mut() {
            if test.tick(&mut pwm, &device.esc, now).is_err() {
                device.esc.fault();
                let _ = test.cancel(&mut pwm, "Hardware capture/output error; test aborted");
                let _ = pwm.disable();
            }
        }
        sensor.tick(
            now,
            device.esc.state() == esc_core::State::Disarmed
                && !device.esc.signal()
                && self_test.as_ref().is_none_or(|test| !test.active()),
        );
        if now >= report_at {
            if json_mode {
                let mut response = device.tick(now);
                // tick can change the watchdog state: apply it before reporting any hardware state.
                if self_test.as_ref().is_none_or(|test| !test.active())
                    && pwm.apply(&device.esc).is_err()
                {
                    device.esc.fault();
                    let _ = pwm.disable();
                }
                response.telemetry = esc_protocol::telemetry(&device.esc, now, false);
                response.telemetry.peripheral = Some(pwm.readback());
                if let Some(test) = &self_test {
                    test.annotate(&mut response, &pwm);
                }
                // Keep optional sensor traffic off heartbeat acknowledgements and bound UART load.
                if now >= sensor_report_at {
                    response.gy91 = sensor.report.clone();
                    sensor_report_at = now + 400;
                }
                console.json(&response);
            } else {
                console.report(now, &device.esc, &pwm, "STATUS");
            }
            report_at = now
                + if !json_mode {
                    1000
                } else if self_test
                    .as_ref()
                    .is_some_and(|test| test.progress.is_some())
                {
                    500
                } else {
                    200
                };
        }
        if console.flush_nonblocking().is_err() {
            device.esc.fault();
            let _ = pwm.disable();
        }
        FreeRtos::delay_ms(5);
    }
}
