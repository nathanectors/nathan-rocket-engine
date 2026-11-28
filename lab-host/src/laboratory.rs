use crate::{
    device::{Connection, Snapshot},
    experiments::{Experiment, RunRecord},
    store::{timestamp, Profile, Store},
    tooling::{self, Spec},
};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Serialize, Default)]
pub struct Job {
    pub busy: bool,
    pub action: String,
    pub status: String,
    pub phase: String,
    pub logs: Vec<String>,
    pub artifact: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobAction {
    Build,
    BuildFlash,
    FlashLast,
    FlashImage,
    Reset,
    Clean,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRequest {
    pub action: JobAction,
    pub port: String,
    pub authorized: bool,
    pub physically_safe: bool,
    pub image: Option<String>,
    pub expected_version: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub selected_profile: String,
    pub device: Snapshot,
    pub job: Job,
    pub profiles: Vec<Profile>,
    pub templates: Vec<Experiment>,
    pub experiments: Vec<Experiment>,
    pub results: Vec<RunRecord>,
    pub data_directory: String,
    pub workflow: crate::workflow::Status,
}
#[derive(Clone)]
pub struct Laboratory {
    pub acoustics: crate::acoustics::Acoustics,
    pub connection: Arc<Mutex<Option<Connection>>>,
    pub store: Store,
    pub(crate) workflow: Arc<Mutex<crate::workflow::Workflow>>,
    last: Arc<Mutex<Snapshot>>,
    pub job: Arc<Mutex<Job>>,
    pub cancel: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
}
impl Laboratory {
    pub fn new(data: PathBuf) -> Result<Self> {
        Ok(Self {
            acoustics: crate::acoustics::Acoustics::new(data.clone())?,
            connection: Arc::new(Mutex::new(None)),
            store: Store::new(data)?,
            workflow: Arc::new(Mutex::new(crate::workflow::Workflow::default())),
            last: Arc::new(Mutex::new(Snapshot::default())),
            job: Arc::new(Mutex::new(Job::default())),
            cancel: Arc::new(AtomicBool::new(false)),
            busy: Arc::new(AtomicBool::new(false)),
        })
    }
    pub fn diagnostic_context(
        &self,
        battery: Option<esc_diagnostics::Battery>,
        esc_model: String,
    ) -> Result<esc_diagnostics::Context> {
        let v = self.view()?;
        Ok(esc_diagnostics::Context {
            device_id: v.device.device.as_ref().and_then(|d| d.device_id.clone()),
            identity_scope: format!(
                "unknown-{}-{}-{}",
                std::process::id(),
                crate::store::process_started_ms(),
                v.device.connection_id
            ),
            firmware: v
                .device
                .device
                .as_ref()
                .map(|d| {
                    format!(
                        "{}:{}:{}",
                        d.firmware_version, d.build_timestamp, d.git_commit
                    )
                })
                .unwrap_or_default(),
            protocol: v
                .device
                .device
                .as_ref()
                .map(|d| d.protocol_version)
                .unwrap_or_default(),
            connected: v.device.connected,
            simulated: v.device.simulated,
            profile: v.selected_profile,
            esc_model,
            battery,
            config: v
                .device
                .telemetry
                .as_ref()
                .map(|t| t.config.clone())
                .unwrap_or_default(),
            signal: v.device.telemetry.as_ref().is_some_and(|t| t.signal),
            firmware_state: v
                .device
                .telemetry
                .as_ref()
                .map(|t| format!("{:?}", t.state))
                .unwrap_or_default(),
            physically_verified: v.workflow.configure_complete && !v.device.simulated,
            experiment_history: v
                .results
                .iter()
                .filter(|r| r.simulated == v.device.simulated)
                .rev()
                .take(20)
                .map(|r| {
                    format!(
                        "{}: {}; observations {:?}",
                        r.definition.name, r.outcome, r.observations
                    )
                })
                .collect(),
        })
    }
    pub fn view(&self) -> Result<View> {
        let device = self
            .connection
            .lock()
            .unwrap()
            .as_ref()
            .map(Connection::view)
            .unwrap_or_else(|| self.last.lock().unwrap().clone());
        let workflow = self.workflow.lock().unwrap().status(&device);
        Ok(View {
            selected_profile: self.store.selection()?.1,
            workflow,
            device: device.clone(),
            job: self.job.lock().unwrap().clone(),
            profiles: self
                .store
                .current_profiles()?
                .into_iter()
                .map(|mut p| {
                    p.review = p
                        .review
                        .map(|r| crate::workflow::applicable_review(&device, &p.config, r));
                    p
                })
                .collect(),
            templates: crate::experiments::templates(),
            experiments: self.store.experiments()?,
            results: self.store.results()?,
            data_directory: self.store.root.to_string_lossy().into(),
        })
    }
    pub fn connected(&self) -> Result<Connection> {
        if self.busy.load(Ordering::SeqCst) {
            bail!("Firmware operation owns the device; emergency STOP remains available");
        }
        self.connection
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("Select and connect a device or simulator"))
    }
    pub fn connect(&self, target: &str, authorized: bool) -> Result<()> {
        if self.busy.load(Ordering::SeqCst) {
            bail!("Wait for firmware operation to finish");
        }
        self.disconnect()?;
        let selection = self.store.selection()?;
        let c = Connection::connect(target, authorized, self.store.clone())?;
        let connection_id = c.view().connection_id;
        *self.connection.lock().unwrap() = Some(c);
        if selection.0 == target && !selection.1.is_empty() {
            let app = self.clone();
            thread::spawn(move || app.restore_after_connect(connection_id, &selection.1));
        }
        Ok(())
    }
    pub fn disconnect(&self) -> Result<()> {
        self.workflow.lock().unwrap().invalidate();
        let existing = { self.connection.lock().unwrap().take() };
        if let Some(c) = existing {
            c.disconnect();
            c.wait_closed()?;
            *self.last.lock().unwrap() = c.view();
        }
        Ok(())
    }
    pub fn stop(&self) -> Result<()> {
        let connection = { self.connection.lock().unwrap().clone() };
        connection
            .ok_or_else(|| anyhow!("No connected device"))?
            .emergency_stop();
        Ok(())
    }
    fn job_log(&self, line: String) {
        let mut job = self.job.lock().unwrap();
        job.logs.push(format!("[{}] {line}", timestamp()));
        if job.logs.len() > 2000 {
            job.logs.remove(0);
        }
    }
    pub fn start_job(&self, r: JobRequest) -> Result<()> {
        if !matches!(r.action, JobAction::Build | JobAction::Clean) {
            if !r.authorized || !r.physically_safe {
                bail!("Explicit authorization and battery-disconnected confirmation are required");
            }
            tooling::validate_port(&r.port)?;
            if r.port.starts_with("simulator") {
                bail!("Flashing/reset require a real serial port");
            }
        }
        if r.expected_version.is_empty()
            || r.expected_version.len() > 64
            || !r
                .expected_version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        {
            bail!("Invalid expected version");
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            bail!("A firmware operation is already active");
        }
        if !matches!(r.action, JobAction::Build | JobAction::Clean) {
            self.workflow.lock().unwrap().invalidate();
        }
        self.cancel.store(false, Ordering::SeqCst);
        *self.job.lock().unwrap() = Job {
            busy: true,
            action: format!("{:?}", r.action),
            status: "Running".into(),
            phase: "Checking development environment".into(),
            ..Default::default()
        };
        let app = self.clone();
        thread::spawn(move || {
            let result = app.execute_job(r);
            let mut j = app.job.lock().unwrap();
            j.busy = false;
            j.phase = if result.is_ok() {
                "Ready".into()
            } else {
                "Installation needs attention".into()
            };
            j.status = match result {
                Ok(()) => "Succeeded".into(),
                Err(e) => format!("Failed: {e:#}"),
            };
            drop(j);
            app.busy.store(false, Ordering::SeqCst);
        });
        Ok(())
    }
    fn run(&self, s: Spec, timeout: u64) -> Result<()> {
        tooling::run(&s, &self.cancel, Duration::from_secs(timeout), |line| {
            self.job_log(line)
        })
    }
    fn safe_close(&self) -> Result<()> {
        let existing = { self.connection.lock().unwrap().take() };
        if let Some(c) = existing {
            let result = (|| -> Result<()> {
                let s = c.view();
                if s.connected {
                    c.emergency_stop();
                    let start = Instant::now();
                    while c
                        .view()
                        .telemetry
                        .is_none_or(|t| t.state != esc_core::State::EmergencyStop)
                    {
                        if start.elapsed() > Duration::from_secs(2) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    c.operation(
                        esc_protocol::Operation::Esc(esc_protocol::Command::Disarm),
                        false,
                    )?;
                    c.operation(
                        esc_protocol::Operation::Esc(esc_protocol::Command::Signal(false)),
                        false,
                    )?;
                    let start = Instant::now();
                    while c
                        .view()
                        .telemetry
                        .is_none_or(|t| t.state != esc_core::State::Disarmed || t.signal)
                    {
                        if start.elapsed() > Duration::from_secs(2) {
                            self.job_log("Safe-stop acknowledgement unavailable. Physical battery disconnect confirmation is required and remains the independent protection.".into());
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                }
                Ok(())
            })();
            c.disconnect();
            let closed = c.wait_closed();
            *self.last.lock().unwrap() = c.view();
            result?;
            closed?;
        }
        Ok(())
    }
    fn execute_job(&self, r: JobRequest) -> Result<()> {
        let root = tooling::root();
        let deployment = !matches!(r.action, JobAction::Build | JobAction::Clean);
        if deployment {
            self.safe_close()?;
        }
        if matches!(r.action, JobAction::Clean) {
            return self.run(
                Spec::new(
                    "cargo",
                    &[
                        "+stable",
                        "clean",
                        "-p",
                        "esc-lab",
                        "--target",
                        tooling::TARGET,
                    ],
                    &root,
                ),
                120,
            );
        }
        if matches!(r.action, JobAction::Reset) {
            self.run(tooling::reset(&root, &r.port, r.authorized)?, 30)?;
            return self.reconnect(&r.port, &r.expected_version);
        }
        let image = if matches!(r.action, JobAction::FlashImage) {
            PathBuf::from(r.image.context("Select a compatible ELF image")?)
        } else {
            tooling::artifact(&root)
        };
        if matches!(r.action, JobAction::Build | JobAction::BuildFlash) {
            self.job.lock().unwrap().phase = "Building firmware".into();
            self.run(tooling::firmware_build(&root)?, 1800)?;
            tooling::validate_image(&image)?;
            tooling::record_build(&root)?;
        }
        if matches!(r.action, JobAction::FlashLast) {
            tooling::last_build(&root)?;
        }
        self.job.lock().unwrap().artifact = Some(image.to_string_lossy().into());
        if deployment {
            self.job.lock().unwrap().phase = "Installing firmware".into();
            self.run(
                tooling::flash(&root, &r.port, &image, r.authorized, r.physically_safe)?,
                180,
            )?;
            self.reconnect(&r.port, &r.expected_version)?;
        }
        Ok(())
    }
    fn reconnect(&self, port: &str, version: &str) -> Result<()> {
        self.job.lock().unwrap().phase = "Reconnecting to device".into();
        let start = Instant::now();
        let mut last = "device not ready".to_string();
        while start.elapsed() < Duration::from_secs(15) {
            if self.cancel.load(Ordering::SeqCst) {
                bail!("Reconnect cancelled");
            }
            match Connection::connect(port, true, self.store.clone()) {
                Ok(c) => {
                    let wait = Instant::now();
                    while wait.elapsed() < Duration::from_secs(3) {
                        let s = c.view();
                        if let Some(error) = s.error {
                            last = error;
                            break;
                        }
                        if s.connected {
                            self.job.lock().unwrap().phase = "Checking installation".into();
                            let device = s.device.context("Missing handshake capabilities")?;
                            if device.simulated || device.firmware_version != version {
                                c.disconnect();
                                c.wait_closed()?;
                                bail!(
                                    "Firmware verification failed: expected {version}, received {}",
                                    device.firmware_version
                                );
                            }
                            if s.telemetry
                                .as_ref()
                                .is_none_or(|t| t.state != esc_core::State::Disarmed || t.signal)
                            {
                                c.disconnect();
                                c.wait_closed()?;
                                bail!("Firmware did not reconnect disarmed with signal off");
                            }
                            *self.connection.lock().unwrap() = Some(c);
                            self.job_log(format!(
                                "Reconnected: firmware {}, git {}, disarmed; signal OFF",
                                device.firmware_version, device.git_commit
                            ));
                            return Ok(());
                        }
                        thread::sleep(Duration::from_millis(20));
                    }
                    c.disconnect();
                    let _ = c.wait_closed();
                }
                Err(e) => last = e.to_string(),
            }
            thread::sleep(Duration::from_millis(200));
        }
        bail!("Reconnect failed: {last}. Re-select port if macOS renamed it.")
    }
    pub fn export_logs(&self, csv: bool) -> Result<String> {
        let state = self.view()?;
        if !csv {
            return Ok(serde_json::to_string_pretty(&state)?);
        }
        let mut out="timestamp_ms,category,level,message,state,pulse_us,frequency_hz,duty_percent,simulated\n".to_string();
        for l in state.device.history {
            let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
            let (st, p, f, d, sim) = l
                .response
                .map(|r| {
                    (
                        format!("{:?}", r.telemetry.state),
                        r.telemetry.pulse_us.to_string(),
                        r.telemetry.config.frequency.to_string(),
                        r.telemetry.duty_percent.to_string(),
                        r.telemetry.simulated.to_string(),
                    )
                })
                .unwrap_or_default();
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{}\n",
                l.timestamp_ms,
                quote(&l.category),
                quote(&l.level),
                quote(&l.message),
                st,
                p,
                f,
                d,
                sim
            ));
        }
        let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        for line in state.job.logs {
            let time = line
                .strip_prefix('[')
                .and_then(|s| s.split(']').next())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or_else(timestamp);
            out.push_str(&format!("{time},firmware,info,{},,,,,\n", quote(&line)));
        }
        for run in state.results {
            for observation in run.observations {
                let message = format!(
                    "{} / {} / actual: {} / beeps: {}",
                    run.definition.name, run.outcome, observation.actual, observation.beeps
                );
                out.push_str(&format!(
                    "{},experiment,info,{},,,,,{}\n",
                    observation.timestamp_ms,
                    quote(&message),
                    run.simulated
                ));
            }
        }
        Ok(out)
    }
    pub fn choose_image(path: &Path) -> Result<String> {
        tooling::validate_image(path)?;
        Ok(path.canonicalize()?.to_string_lossy().into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jobs_reject_unauthorized_physical_actions() {
        let lab = Laboratory::new(std::env::temp_dir().join(format!("lab-jobs-{}", timestamp())))
            .unwrap();
        let r = JobRequest {
            action: JobAction::BuildFlash,
            port: "/dev/cu.none".into(),
            authorized: false,
            physically_safe: false,
            image: None,
            expected_version: "0.2.0".into(),
        };
        assert!(lab.start_job(r).is_err());
        assert!(!lab.view().unwrap().job.busy);
    }
    #[test]
    fn simultaneous_jobs_are_rejected_before_spawning() {
        let lab = Laboratory::new(std::env::temp_dir().join(format!(
            "lab-exclusive-{}-{}",
            std::process::id(),
            timestamp()
        )))
        .unwrap();
        lab.busy.store(true, Ordering::SeqCst);
        let r = JobRequest {
            action: JobAction::Build,
            port: String::new(),
            authorized: false,
            physically_safe: false,
            image: None,
            expected_version: "0.2.0".into(),
        };
        assert!(lab.start_job(r).is_err());
    }
}
