//! Explicitly authorized microphone capture. Never connects to a controller or sends commands.
use anyhow::{bail, Context, Result};
use lab_host::{acoustics::Action, laboratory::Laboratory};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 || args[0] != "--approve-ten-second-microphone" {
        bail!("Usage: listen_only --approve-ten-second-microphone REPORT_DIRECTORY");
    }
    let lab = Laboratory::new(PathBuf::from(&args[1]))?;
    let microphones = lab_host::acoustics::Acoustics::microphones()?;
    println!("Microphones: {microphones:?}");
    let device = microphones
        .iter()
        .find(|m| m.id.contains("BuiltInMicrophone"))
        .context("Built-in microphone not found; select a physical input in the desktop")?
        .id
        .clone();
    println!("Selected physical input: {device}");
    let snapshot = lab.view()?.device;
    let context = lab.diagnostic_context(None, "WANGCL 40A; sound meaning unverified".into())?;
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
            lab.acoustics.stop_all();
            bail!("{error}");
        }
        if let Some(r) = &audio.current {
            if r.analysis.duration_ms >= 10_000. {
                break;
            }
        }
        if start.elapsed() > Duration::from_secs(30) {
            lab.acoustics.stop_all();
            bail!("No complete microphone capture within 30 seconds; starting {}, listening {}, samples {:?}", audio.starting, audio.listening, audio.current.as_ref().map(|r| r.analysis.sample_count));
        }
        thread::sleep(Duration::from_millis(100));
    }
    lab.acoustics.stop();
    thread::sleep(Duration::from_secs(1));
    let audio = lab.acoustics.view(&snapshot)?;
    let recording = audio.current.context("No microphone recording")?;
    println!("{}", serde_json::to_string_pretty(&recording)?);
    lab.acoustics.act(Action::Save{label:"Physical beep baseline; no PWM commands".into(),observations:"Operator confirmed ESC powered and beeping, secured unloaded motor, jumper removed. This recorder does not access USB or command PWM.".into()},context,&snapshot,true)?;
    std::fs::write(
        PathBuf::from(&args[1]).join("baseline.json"),
        serde_json::to_vec_pretty(&recording)?,
    )?;
    lab.acoustics.stop_all();
    Ok(())
}
