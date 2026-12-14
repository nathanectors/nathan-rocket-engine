//! Explicit operator-confirmed restricted five-second test using the production experiment runner.
use anyhow::{bail, Context, Result};
use esc_core::{
    command::Command,
    experiment::{Experiment, Step},
    State,
};
use lab_host::laboratory::Laboratory;
use std::{
    io::{self, BufRead},
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 || args[0] != "--battery-disconnected-secured-motor" {
        bail!("Usage: supervised_motor_test --battery-disconnected-secured-motor PORT REPORT_DIRECTORY; requires operator authorization and physical armed confirmation");
    }
    let lab = Laboratory::new(PathBuf::from(&args[2]))?;
    let result = run(&lab, &args);
    let _ = lab.stop();
    thread::sleep(Duration::from_millis(150));
    let _ = lab.disconnect();
    result
}
fn run(lab: &Laboratory, args: &[String]) -> Result<()> {
    lab.connect(&args[1], true)?;
    let c = lab.connected()?;
    let start = Instant::now();
    loop {
        let s = c.view();
        if let Some(e) = s.error {
            bail!("{e}");
        }
        if s.connected && s.telemetry.is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            bail!("Handshake timeout");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let s = c.view();
    let t = s.telemetry.context("No telemetry")?;
    if t.state == State::EmergencyStop {
        println!("Explicit recovery of prior supervised-test STOP while battery disconnected");
        lab.control(lab_host::workflow::Control::Disable, true)?;
    } else if t.state != State::Disarmed || t.signal {
        bail!("Requires disarmed / signal OFF; no fault or unexpected active-state recovery");
    }
    let start = Instant::now();
    loop {
        if c.view()
            .telemetry
            .as_ref()
            .is_some_and(|t| t.state == State::Disarmed && !t.signal)
        {
            break;
        }
        if start.elapsed() > Duration::from_secs(3) {
            bail!("Disarm not acknowledged");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let mut config = c.view().telemetry.context("No telemetry")?.config;
    if config.frequency != 50
        || config.mode != esc_core::config::Mode::Unidirectional
        || config.stop() != 1000
        || config.arming_pulse.unwrap_or(config.stop()) != 1000
        || config.test_min != 1000
        || config.test_max < 1100
        || config.test_max > 1100
    {
        bail!("Configuration does not match the reviewed 50 Hz, 1000 us stop, 1100 us restricted test; no settings widened");
    }
    config.selected = true;
    let experiment=Experiment{name:"Supervised five-second restricted motor test".into(),objective:"One operator-confirmed 1100 us command for five seconds, then STOP; physical rotation unverified".into(),preconditions:vec!["Operator confirmed secured unloaded motor, no propeller, loopback removed, battery initially disconnected and independent battery disconnect available".into()],expected:"Unknown until operator observes actual motion; no automatic retry or escalation".into(),steps:vec![Step::DisablePwm,Step::Configure{config:config.clone()},Step::EnablePwm,Step::Wait{ms:config.arming_duration_ms},Step::Confirm{prompt:"Confirm the physical ESC armed indication was observed; silence/time alone is insufficient. No throttle until separate operator response.".into(),confirm_armed:true},Step::SetPulse{us:1100},Step::Wait{ms:5000},Step::SetPulse{us:config.stop()},Step::Observe{prompt:"At minimum after bounded motor test. Record physical motion before ending the session.".into()},Step::Stop]};
    experiment.validate()?;
    std::fs::write(
        PathBuf::from(&args[2]).join("experiment.json"),
        serde_json::to_vec_pretty(&experiment)?,
    )?;
    let (tx, rx) = mpsc::sync_channel(2);
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    c.start(experiment, true)?;
    let start = Instant::now();
    let mut armed_signal = false;
    let mut requested = false;
    let mut confirmed = false;
    let mut saw_running = false;
    let mut saw_active = false;
    let mut observation_announced = false;
    loop {
        let s = c.view();
        if let Some(e) = &s.error {
            bail!("{e}");
        }
        let t = s.telemetry.as_ref().context("Telemetry unavailable")?;
        saw_active |= s.experiment.active;
        if t.state == State::Arming && t.signal && !armed_signal {
            println!("CONNECT NOW: 50 Hz / 1000 us startup signal verified. Awaiting explicit physical armed indication; no throttle yet. Maximum total test window 60 seconds.");
            armed_signal = true;
        }
        if s.experiment.waiting.is_some() && !requested {
            println!("WAITING FOR OPERATOR: send exactly OBSERVED_ARMED only after the physical armed indication. Send STOP or any other response to abort.");
            requested = true;
        }
        if saw_running
            && s.experiment.waiting.is_some()
            && !s.experiment.confirm_armed
            && !observation_announced
        {
            println!("MOTOR COMMAND ENDED: minimum pulse remains active; heartbeat maintained. Send RESULT followed by actual motion observations to save and STOP, or STOP to abort. No new throttle is scheduled.");
            observation_announced = true;
        }
        if let Ok(line) = rx.try_recv() {
            if !confirmed && line.trim() == "OBSERVED_ARMED" && s.experiment.confirm_armed {
                c.resume("Operator explicitly confirmed the physical armed indication during this session".into(), "No automatic acoustic arming inference".into(), true)?;
                confirmed = true;
            } else if confirmed
                && !s.experiment.confirm_armed
                && s.experiment.waiting.is_some()
                && line.starts_with("RESULT ")
            {
                c.resume(
                    line.trim_start_matches("RESULT ").into(),
                    "Acoustic result requires recorded evidence".into(),
                    false,
                )?;
            } else {
                bail!("Operator aborted or response arrived outside its confirmation gate");
            }
        }
        if t.state == State::Running && t.pulse_us == 1100 && !saw_running {
            println!("FIVE-SECOND TEST ACTIVE: 1100 us at 50 Hz; automatic STOP scheduled; disconnect battery immediately on unexpected behavior.");
            saw_running = true;
        }
        if saw_active && !s.experiment.active {
            std::fs::write(
                PathBuf::from(&args[2]).join("controller.json"),
                serde_json::to_vec_pretty(&s)?,
            )?;
            println!("TEST ENDED: {:?}, pulse {} us. Running command observed: {}. Physical rotation still requires operator observation.",t.state,t.pulse_us,saw_running);
            if !saw_running {
                bail!("No acknowledged running command; inspect report");
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            bail!(
                "Supervised test deadline; STOP requested without automatic confirmation or retry"
            );
        }
        thread::sleep(Duration::from_millis(25));
    }
    // Retain the STOP latch; transport disconnection ends the heartbeat.
    c.operation(esc_protocol::Operation::Esc(Command::Stop), false)?;
    Ok(())
}
