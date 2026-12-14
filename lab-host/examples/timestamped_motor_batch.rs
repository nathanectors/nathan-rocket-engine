//! Explicitly approved, timestamped physical bench series. No automatic arming confirmation.
use anyhow::{bail, Context, Result};
use esc_core::{
    command::Command,
    config::{Config, Mode},
    experiment::{Experiment, Step},
    State,
};
use esc_protocol::{Operation, Request};
use lab_host::{device::Log, laboratory::Laboratory, store::timestamp};
use serde_json::json;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
const POINTS: [u32; 9] = [1100, 1150, 1200, 1250, 1300, 1350, 1400, 1450, 1500];
fn clock(ms: u64) -> String {
    let seconds = ms / 1000 % 86400;
    format!(
        "{:02}:{:02}:{:02}.{:03} UTC",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        ms % 1000
    )
}
struct Journal {
    file: File,
}
impl Journal {
    fn entry(&mut self, event: &str, details: serde_json::Value) -> Result<()> {
        let ms = timestamp();
        let line = json!({"timestamp_ms":ms,"time_utc":clock(ms),"event":event,"details":details});
        writeln!(self.file, "{line}")?;
        self.file.flush()?;
        println!("{} {} {}", clock(ms), event, details);
        io::stdout().flush()?;
        Ok(())
    }
    fn protocol(&mut self, log: &Log) -> Result<()> {
        writeln!(
            self.file,
            "{}",
            json!({"timestamp_ms":log.timestamp_ms,"time_utc":clock(log.timestamp_ms),"event":"protocol","details":log})
        )?;
        self.file.flush()?;
        Ok(())
    }
}
fn definition(restore: Config) -> Experiment {
    let mut steps=vec![Step::EnablePwm,Step::Wait{ms:restore.arming_duration_ms},Step::Confirm{prompt:"Confirm the physical ESC armed indication was recognised in this session. No throttle before explicit operator confirmation.".into(),confirm_armed:true}];
    for us in POINTS {
        steps.extend([
            Step::SetPulse { us },
            Step::Wait { ms: 3000 },
            Step::SetPulse { us: 1000 },
            Step::Wait { ms: 7000 },
        ]);
    }
    steps.extend([
        Step::DisablePwm,
        Step::Configure { config: restore },
        Step::Stop,
    ]);
    Experiment{name:"Operator-approved timestamped 1100–1500 us batch".into(),objective:"One variable: pulse width; 50 Hz; each trial 3 seconds with 7 seconds at stop. Stop on operator report. No physical motion inferred.".into(),preconditions:vec!["Operator authorized powered unloaded bench tests, no blades, motor secured, independent battery disconnect accessible".into(),"Explicit volatile 1000–1500 us operating-range grant; no saved range grant".into()],expected:"Operator reports actual movement and timestamps. Command ACK or sound alone is not motor success.".into(),steps}
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 || args[0] != "--approve-powered-bench-1000-1500" {
        bail!("Usage: timestamped_motor_batch --approve-powered-bench-1000-1500 PORT REPORT_DIRECTORY. Explicit operator approval required. Gate: type OBSERVED_ARMED; STOP/MOVEMENT/any other input aborts immediately.");
    }
    let root = PathBuf::from(&args[2]);
    fs::create_dir_all(&root)?;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("events.jsonl"))?;
    let mut journal = Journal { file };
    let lab = Laboratory::new(root.clone())?;
    let result = run(&lab, &args, &mut journal);
    let _ = lab.stop();
    thread::sleep(Duration::from_millis(150));
    if let Ok(view) = lab.view() {
        let _ = fs::write(
            root.join("final-controller.json"),
            serde_json::to_vec_pretty(&view.device)?,
        );
    }
    let _=journal.entry(if result.is_ok(){"batch_finished"}else{"batch_stopped"},json!({"result":result.as_ref().err().map(ToString::to_string),"physical_rotation":"operator observation required; not inferred","stop_requested":true}));
    let _ = lab.disconnect();
    result
}
fn run(lab: &Laboratory, args: &[String], journal: &mut Journal) -> Result<()> {
    journal.entry("authorized_plan",json!({"pulse_points_us":POINTS,"frequency_hz":50,"stop_us":1000,"pulse_ms":3000,"rest_ms":7000,"ceiling_us":1500,"deadline_seconds":180,"calibration":false,"battery":"Operator says connected; voltage not measured"}))?;
    lab.connect(&args[1], true)?;
    let c = lab.connected()?;
    let deadline = Instant::now();
    loop {
        let s = c.view();
        if let Some(error) = s.error {
            bail!("{error}");
        }
        if s.connected && s.telemetry.is_some() {
            break;
        }
        if deadline.elapsed() > Duration::from_secs(10) {
            bail!("Handshake timeout");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let s = c.view();
    if !lab_host::transmitter::compatible(&s) {
        bail!("Incompatible controller");
    }
    let t = s.telemetry.context("No telemetry")?;
    if t.state == State::Fault {
        bail!("Hardware fault: no automatic recovery");
    }
    if t.state == State::EmergencyStop {
        journal.entry("explicit_stop_recovery",json!({"reason":"Operator authorized this new supervised bench session","output_after_recovery":"disabled"}))?;
        lab.transmitter_control(lab_host::transmitter::Control::Recover, true)?;
    } else if t.state != State::Disarmed || t.signal {
        bail!("Unexpected active state; stop and inspect before changing configuration");
    }
    let start = Instant::now();
    while !c
        .view()
        .telemetry
        .as_ref()
        .is_some_and(|t| t.state == State::Disarmed && !t.signal)
    {
        if start.elapsed() > Duration::from_secs(3) {
            bail!("Disarm/off not acknowledged");
        }
        thread::sleep(Duration::from_millis(25));
    }
    let mut restore = c.view().telemetry.context("No config readback")?.config;
    if restore.mode != Mode::Unidirectional
        || restore.frequency != 50
        || restore.min != 1000
        || restore.output_pin != 25
        || restore.arming_pulse.unwrap_or(1000) != 1000
    {
        bail!("Current configuration differs from reviewed 50 Hz / GPIO25 / 1000 us stop hypothesis; no blind parameter replacement");
    }
    restore.selected = true;
    restore.test_min = 1000;
    restore.test_max = restore.test_max.min(1100);
    let mut config = restore.clone();
    config.test_max = 1500;
    config.heartbeat_ms = 1000;
    config.validate().map_err(anyhow::Error::msg)?;
    c.operation(
        Operation::Configure {
            config: config.clone(),
            confirm_extended_range: true,
        },
        true,
    )?;
    let start = Instant::now();
    loop {
        let s = c.view();
        if let Some(error) = s.error {
            bail!("{error}");
        }
        if s.telemetry.as_ref().is_some_and(|t| t.config == config) {
            break;
        }
        if start.elapsed() > Duration::from_secs(3) {
            bail!("Explicit range configuration not acknowledged");
        }
        thread::sleep(Duration::from_millis(25));
    }
    journal.entry(
        "range_acknowledged",
        json!({"config":config,"grant":"explicit for this batch only; not saved"}),
    )?;
    let plan = definition(restore);
    plan.validate()?;
    fs::write(
        PathBuf::from(&args[2]).join("plan.json"),
        serde_json::to_vec_pretty(&plan)?,
    )?;
    let (tx, rx) = mpsc::sync_channel(4);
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
    c.start(plan, true)?;
    let start = Instant::now();
    let mut seen = HashSet::new();
    let mut armed_signal = false;
    let mut confirmed = false;
    let mut gate = false;
    let mut active_seen = false;
    let mut last_output = None;
    loop {
        let s = c.view();
        if let Some(error) = &s.error {
            bail!("{error}");
        }
        for log in &s.protocol_history {
            let key = (
                log.timestamp_ms,
                log.category.clone(),
                log.message.clone(),
                log.response.as_ref().and_then(|r| r.id),
            );
            if seen.insert(key) {
                journal.protocol(log)?;
                if log.level == "error" {
                    bail!("Controller rejected a command: {}", log.message);
                }
                if log.category == "command" {
                    if let Ok(request) = serde_json::from_str::<Request>(&log.message) {
                        if let Operation::Esc(Command::Pwm(us)) = request.command {
                            journal.entry("pulse_command_sent",json!({"pulse_us":us,"frequency_hz":50,"wire_timestamp_ms":log.timestamp_ms,"wire_time_utc":clock(log.timestamp_ms),"trial":POINTS.iter().position(|p|*p==us).map(|i|i+1)}))?;
                        }
                    }
                }
            }
        }
        let t = s.telemetry.as_ref().context("Telemetry missing")?;
        if t.state == State::Fault {
            bail!("Hardware fault");
        }
        active_seen |= s.experiment.active;
        if t.state == State::Arming && t.signal && !armed_signal {
            journal.entry("arming_pulse_active",json!({"pulse_us":1000,"frequency_hz":50,"required":"Operator must recognise physical armed indication and send OBSERVED_ARMED once; no throttle before that"}))?;
            armed_signal = true;
        }
        if s.experiment.confirm_armed && !gate {
            journal.entry(
                "waiting_for_observed_arming",
                json!({"input":"OBSERVED_ARMED, or STOP to abort","automatic_confirmation":false}),
            )?;
            gate = true;
        }
        match rx.try_recv() {
            Ok(line) => {
                if line.trim() == "OBSERVED_ARMED" && s.experiment.confirm_armed && !confirmed {
                    journal.entry(
                        "operator_confirmed_arming",
                        json!({"source":"Explicit operator reply during this session"}),
                    )?;
                    c.resume(
                        "Operator recognised and observed the physical armed indication".into(),
                        "No acoustic inference".into(),
                        true,
                    )?;
                    confirmed = true;
                } else {
                    bail!("Operator report/STOP: {}", line.trim());
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => bail!("Operator control channel closed"),
            Err(mpsc::TryRecvError::Empty) => (),
        }
        let output = (t.state, t.signal, t.pulse_us);
        if last_output != Some(output) {
            journal.entry("controller_output_acknowledged",json!({"state":t.state,"signal_requested":t.signal,"commanded_pulse_us":t.pulse_us,"frequency_hz":t.config.frequency,"sdk_readback":t.peripheral,"physical_rotation":"not measured"}))?;
            last_output = Some(output);
        }
        if active_seen && !s.experiment.active {
            journal.entry("sequence_ended",json!({"state":t.state,"signal_requested":t.signal,"pulse_us":t.pulse_us,"restored_limit_us":t.config.test_max}))?;
            break;
        }
        if start.elapsed() > Duration::from_secs(180) {
            bail!("180-second hard session deadline; no automatic retry");
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_plan_preserves_stop_between_every_trial_and_ends_disabled_with_conservative_limits()
    {
        let plan = definition(Config {
            selected: true,
            ..Config::default()
        });
        plan.validate().unwrap();
        let pulses: Vec<_> = plan
            .steps
            .iter()
            .filter_map(|s| {
                if let Step::SetPulse { us } = s {
                    Some(*us)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(pulses.len(), 18);
        for (pair, target) in pulses.chunks_exact(2).zip(POINTS) {
            assert_eq!(pair, [target, 1000]);
            assert!(target <= 1500);
        }
        assert!(matches!(
            plan.steps[2],
            Step::Confirm {
                confirm_armed: true,
                ..
            }
        ));
        assert!(matches!(plan.steps.last(), Some(Step::Stop)));
        assert!(matches!(plan.steps[plan.steps.len() - 3], Step::DisablePwm));
    }
    #[test]
    fn extended_range_is_rejected_without_explicit_confirmation() {
        let mut core = esc_core::Esc::new();
        core.execute(Command::Disarm, 0).unwrap();
        let config = Config {
            test_max: 1500,
            ..Config::default()
        };
        assert!(core.configure(config.clone(), false).is_err());
        assert!(core.configure(config, true).is_ok());
    }
}
