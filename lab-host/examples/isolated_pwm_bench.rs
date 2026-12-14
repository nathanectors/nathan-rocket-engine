//! Explicitly authorized physical bench runner using the desktop's production backend.
use anyhow::{bail, Context, Result};
use lab_host::laboratory::{JobAction, JobRequest, Laboratory};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 4 || args[0] != "--esc-disconnected-gpio25-to-gpio32" {
        bail!("Usage: isolated_pwm_bench --esc-disconnected-gpio25-to-gpio32 PORT ELF REPORT_DIRECTORY (requires explicit operator authorization; runs 3 isolated tests)");
    }
    let lab = Laboratory::new(PathBuf::from(&args[3]))?;
    let result = run(&lab, &args);
    if result.is_err() {
        let _ = lab.stop();
        thread::sleep(Duration::from_millis(100));
    }
    let _ = lab.disconnect();
    result
}
fn run(lab: &Laboratory, args: &[String]) -> Result<()> {
    lab.start_job(JobRequest {
        action: JobAction::FlashImage,
        port: args[1].clone(),
        authorized: true,
        physically_safe: true,
        image: Some(args[2].clone()),
        expected_version: "0.2.0".into(),
    })?;
    let start = Instant::now();
    let mut logged = 0;
    loop {
        let view = lab.view()?;
        for line in view.job.logs.iter().skip(logged) {
            println!("{line}");
        }
        logged = view.job.logs.len();
        if !view.job.busy {
            if !view.workflow.setup_complete {
                bail!(
                    "Installation did not establish GPIO32 capability: {}",
                    view.job.status
                );
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(180) {
            lab.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            bail!("Installation timed out");
        }
        thread::sleep(Duration::from_millis(100));
    }
    for run in 1..=3 {
        let previous = lab.view()?.device.pwm_test.map(|p| p.run_id);
        lab.pwm_self_test(true, true)?;
        let start = Instant::now();
        let mut state = String::new();
        loop {
            let view = lab.view()?;
            if let Some(error) = &view.device.error {
                bail!("Controller: {error}");
            }
            if let Some(progress) = &view.device.pwm_test {
                if Some(progress.run_id) != previous {
                    let summary = format!(
                        "run {run}: {} {}/{} {} {}",
                        progress.phase,
                        progress.completed,
                        progress.total,
                        progress.verdict,
                        progress.message
                    );
                    if summary != state {
                        println!("{summary}");
                        state = summary;
                    }
                    if !progress.active && view.device.pwm_cases.len() == progress.completed {
                        let path = PathBuf::from(&args[3]).join(format!("run-{run}.json"));
                        std::fs::write(&path, serde_json::to_vec_pretty(&view.device)?)?;
                        for case in &view.device.pwm_cases {
                            println!(
                                "case {} {}Hz {}us: {} {:?} {}",
                                case.index,
                                case.requested.frequency_hz,
                                case.requested.pulse_us,
                                case.status,
                                case.measured,
                                case.reason
                            );
                        }
                        let telemetry = view
                            .device
                            .telemetry
                            .as_ref()
                            .context("No final telemetry")?;
                        if progress.verdict != "pass"
                            || progress.input_pin != 32
                            || progress.completed != esc_core::pwm_test::POINTS.len()
                            || view.device.pwm_cases.iter().any(|c| c.status != "pass")
                            || telemetry.signal
                            || telemetry.state != esc_core::State::Disarmed
                        {
                            bail!("Run {run} did not pass safely; report {}", path.display());
                        }
                        println!(
                            "PASS {run}/3; output OFF, disarmed; report {}",
                            path.display()
                        );
                        break;
                    }
                }
            }
            if start.elapsed() > Duration::from_secs(30) {
                bail!("Self-test timed out");
            }
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}
