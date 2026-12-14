//! Operator-approved, battery-disconnected startup observation; no throttle or confirm-armed.
use anyhow::{bail, Result};
use lab_host::{acoustics::Action, laboratory::Laboratory};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !(args.len() == 3 || (args.len() == 4 && args[3] == "--recover-prior-test-stop"))
        || args[0] != "--battery-disconnected-secured-motor"
    {
        bail!("Usage: startup_observation --battery-disconnected-secured-motor PORT REPORT_DIRECTORY; explicit operator approval required");
    }
    let lab = Laboratory::new(PathBuf::from(&args[2]))?;
    let result = run(&lab, &args);
    let _ = lab.stop();
    thread::sleep(Duration::from_millis(150));
    lab.acoustics.stop_all();
    let _ = lab.disconnect();
    result
}
fn run(lab: &Laboratory, args: &[String]) -> Result<()> {
    lab.connect(&args[1], true)?;
    let start = Instant::now();
    loop {
        let view = lab.view()?;
        if let Some(error) = view.device.error {
            bail!("{error}");
        }
        if view.device.connected && view.device.telemetry.is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            bail!("Handshake timed out");
        }
        thread::sleep(Duration::from_millis(50));
    }
    if args
        .get(3)
        .is_some_and(|a| a == "--recover-prior-test-stop")
    {
        let state = lab.view()?.device.telemetry.map(|t| t.state);
        if state != Some(esc_core::State::EmergencyStop) {
            bail!("Explicit prior-test STOP recovery requires EmergencyStop; faults are never recovered here");
        }
        lab.control(lab_host::workflow::Control::Disable, true)?;
        let start = Instant::now();
        loop {
            let view = lab.view()?;
            if view
                .device
                .telemetry
                .as_ref()
                .is_some_and(|t| t.state == esc_core::State::Disarmed && !t.signal)
            {
                break;
            }
            if start.elapsed() > Duration::from_secs(3) {
                bail!("Explicit disarm/signal-OFF recovery not acknowledged");
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    let snapshot = lab.view()?.device;
    let initial = snapshot
        .telemetry
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("No telemetry"))?;
    println!(
        "Verified initial state: {:?}; signal {}; pulse {} us; {} Hz",
        initial.state, initial.signal, initial.pulse_us, initial.config.frequency
    );
    let context =
        lab.diagnostic_context(None, "WANGCL 40A; 1000 us startup hypothesis only".into())?;
    let devices = lab_host::acoustics::Acoustics::microphones()?;
    let device = devices
        .iter()
        .find(|m| m.id.contains("BuiltInMicrophone"))
        .ok_or_else(|| anyhow::anyhow!("Built-in microphone unavailable"))?
        .id
        .clone();
    lab.acoustics.act(
        Action::Start {
            device,
            settings: esc_audio::Settings::default(),
        },
        context.clone(),
        &snapshot,
        true,
    )?;
    let start = Instant::now();
    loop {
        let audio = lab.acoustics.view(&snapshot)?;
        if let Some(error) = audio.error {
            bail!("{error}");
        }
        if audio.listening
            && audio
                .current
                .as_ref()
                .is_some_and(|r| r.analysis.duration_ms >= 500.)
        {
            break;
        }
        if start.elapsed() > Duration::from_secs(15) {
            bail!("Microphone did not start; no startup signal sent");
        }
        thread::sleep(Duration::from_millis(50));
    }
    lab.diagnostic_startup(true, true)?;
    let start = Instant::now();
    let mut announced = false;
    while start.elapsed() < Duration::from_secs(9) {
        let view = lab.view()?;
        if let Some(error) = view.device.error {
            bail!("{error}");
        }
        if let Some(t) = &view.device.telemetry {
            if t.signal && t.state == esc_core::State::Arming && t.pulse_us == 1000 && !announced {
                println!("STARTUP SIGNAL ACTIVE: 50 Hz / 1000 us. Reconnect ESC battery now; STOP will be requested after eight seconds. No throttle or confirm-armed will be sent.");
                announced = true;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    lab.acoustics.stop();
    thread::sleep(Duration::from_millis(500));
    let view = lab.view()?;
    std::fs::write(
        PathBuf::from(&args[2]).join("controller.json"),
        serde_json::to_vec_pretty(&view.device)?,
    )?;
    let audio = lab.acoustics.view(&view.device)?;
    if let Some(error) = audio.error {
        bail!("{error}");
    }
    lab.acoustics.act(Action::Save{label:"Physical minimum-pulse startup observation".into(),observations:"Started with operator-confirmed disconnected ESC battery. Eight-second existing startup lease; no throttle or CONFIRM_ARMED sent. Operator must report physical response.".into()},context,&view.device,true)?;
    println!("Observation complete: STOP requested. Reports at {}. Physical arming/rotation remain unconfirmed.",args[2]);
    Ok(())
}
