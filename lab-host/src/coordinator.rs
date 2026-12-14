//! Native orchestration owns execution; the reusable planner has no transport access.
use crate::{
    acoustics::{Action, Recording},
    laboratory::Laboratory,
    store::timestamp,
};
use anyhow::{bail, Context, Result};
use esc_diagnostics::{
    feedback::{self, Candidate, Plan, ResultRecord},
    Context as DiagnosticContext,
};
use serde::Serialize;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Clone, Serialize)]
pub struct View {
    pub phase: String,
    pub activity: String,
    pub busy: bool,
    pub plan: Option<Plan>,
    pub results: Vec<ResultRecord>,
    pub error: Option<String>,
}
#[derive(Clone)]
pub struct Coordinator {
    root: PathBuf,
    state: Arc<Mutex<View>>,
    cancelled: Arc<AtomicBool>,
}
impl Coordinator {
    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let mut paths = fs::read_dir(&root)?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.sort();
        let mut results = vec![];
        for path in paths {
            if path.extension().is_some_and(|e| e == "json") {
                results.push(serde_json::from_slice(&fs::read(path)?)?);
            }
        }
        Ok(Self {
            root,
            state: Arc::new(Mutex::new(View {
                phase: "idle".into(),
                activity: "Start an investigation; no active command is restored".into(),
                busy: false,
                plan: None,
                results,
                error: None,
            })),
            cancelled: Arc::new(AtomicBool::new(true)),
        })
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut s) = self.state.try_lock() {
            s.phase = "stopped".into();
            s.activity = "Stopped. Recovery never resumes an interrupted command".into();
        }
    }
    fn phase(&self, phase: &str, activity: &str) {
        let mut s = self.state.lock().unwrap();
        s.phase = phase.into();
        s.activity = activity.into();
    }
    pub fn view(&self, lab: &Laboratory) -> Result<View> {
        let snapshot = lab.view()?.device;
        let audio = lab.acoustics.view(&snapshot)?;
        let context = audio
            .active_session
            .as_ref()
            .map(|s| s.context.clone())
            .unwrap_or(lab.diagnostic_context(None, "WANGCL 40A".into())?);
        let observations = audio
            .active_session
            .as_ref()
            .map(|s| s.observations.as_slice())
            .unwrap_or(&[]);
        let mut state = self.state.lock().unwrap();
        if state.phase != "idle" {
            let plan = feedback::plan(&context, observations, &state.results);
            if !state.busy && !["stopped", "error"].contains(&state.phase.as_str()) {
                state.phase = plan.phase.clone();
                state.activity = plan.explanation.clone();
            }
            if ["EmergencyStop", "Fault"].contains(&context.firmware_state.as_str()) && !state.busy
            {
                state.phase = "fault_or_emergency_stop".into();
                state.activity = plan.explanation.clone();
            }
            state.plan = Some(plan);
        }
        Ok(state.clone())
    }
    pub fn begin(&self, lab: Laboratory) -> Result<()> {
        {
            let mut s = self.state.lock().unwrap();
            if s.busy {
                bail!("Stop the current investigation first");
            }
            s.busy = true;
            s.error = None;
            s.phase = "software_analysis".into();
            s.activity = "Reviewing recorded evidence; no motor commands".into();
        }
        self.cancelled.store(false, Ordering::SeqCst);
        let this = self.clone();
        thread::spawn(move || {
            let result = (|| -> Result<()> {
                let device = lab.view()?.device;
                let audio = lab.acoustics.view(&device)?;
                let context = audio
                    .active_session
                    .context("Start the diagnostic session first")?
                    .context;
                for recording in audio.saved.iter().filter(|r| {
                    !r.reference
                        && r.context.scope() == context.scope()
                        && (r.analysis.behaviour.is_none() || r.reanalysis.is_none())
                }) {
                    this.check_cancel()?;
                    this.wait_analysis(&lab, Duration::from_secs(90))?;
                    this.phase("analysing","Reanalysing saved audio and comparing segmentations; physical commands unchanged");
                    lab.acoustics.act(
                        Action::Reanalyze {
                            id: recording.id.clone(),
                            automatic: true,
                            settings: esc_audio::Settings::default(),
                        },
                        context.clone(),
                        &device,
                        false,
                    )?;
                    this.wait_analysis(&lab, Duration::from_secs(90))?;
                }
                Ok(())
            })();
            this.finish(&lab, result);
        });
        Ok(())
    }
    fn check_cancel(&self) -> Result<()> {
        if self.cancelled.load(Ordering::SeqCst) {
            bail!("Investigation cancelled");
        }
        Ok(())
    }
    fn wait_analysis(&self, lab: &Laboratory, timeout: Duration) -> Result<()> {
        let start = Instant::now();
        loop {
            self.check_cancel()?;
            let audio = lab.acoustics.view(&lab.view()?.device)?;
            if !audio.analyzing && !audio.finalizing {
                return Ok(());
            }
            if start.elapsed() > timeout {
                bail!("Audio analysis timed out");
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn finish(&self, lab: &Laboratory, result: Result<()>) {
        let mut s = self.state.lock().unwrap();
        s.busy = false;
        if self.cancelled.load(Ordering::SeqCst) {
            s.phase = "stopped".into();
        } else if let Err(e) = result {
            s.phase = "error".into();
            s.activity =
                "Investigation failed safely; inspect before approving another test".into();
            s.error = Some(e.to_string());
        } else {
            s.phase = "physical_verification_required".into();
            s.activity = "Result analysed; selecting the next supported investigation".into();
        }
        drop(s);
        let _ = self.view(lab);
    }
    pub fn approve(
        &self,
        lab: Laboratory,
        key: String,
        authorized: bool,
        battery_disconnected: bool,
        microphone: String,
        allow_audio: bool,
    ) -> Result<()> {
        if !authorized {
            bail!("Explicit approval of signal output and microphone capture is required");
        }
        let view = self.view(&lab)?;
        if view.busy {
            bail!("Another investigation is active");
        }
        let candidate = view
            .plan
            .context("Start investigation first")?
            .candidates
            .into_iter()
            .find(|c| c.key == key)
            .context("Proposal changed; review the current proposal")?;
        if !candidate.supported || candidate.battery_disconnected != battery_disconnected {
            bail!("Unsupported proposal or battery condition changed");
        }
        let audio = lab.acoustics.view(&lab.view()?.device)?;
        if audio.listening || audio.starting || audio.analyzing || audio.finalizing || audio.playing
        {
            bail!(
                "Stop listening/playback and wait for analysis before approving a coordinated test"
            );
        }
        let context = audio
            .active_session
            .context("Start investigation first")?
            .context;
        if !context.simulated && !allow_audio {
            bail!("Physical execution is unavailable in the automated test adapter");
        }
        {
            let mut s = self.state.lock().unwrap();
            if s.busy {
                bail!("Another investigation is active");
            }
            s.busy = true;
            s.error = None;
        }
        self.cancelled.store(false, Ordering::SeqCst);
        let this = self.clone();
        thread::spawn(move || {
            let started = timestamp();
            let mut record = ResultRecord {
                id: format!("{}-{}", started, candidate.id),
                started_ms: started,
                completed_ms: started,
                candidate: candidate.clone(),
                context: context.clone(),
                peripheral: context.peripheral.clone(),
                recording: None,
                analysis: None,
                observations: vec![],
                outcome: "incomplete".into(),
                comparison: vec![],
                interpretation: vec![],
                uncertainties: vec![],
                simulated: context.simulated,
                session: None,
            };
            let result = this.execute(
                &lab,
                &candidate,
                context,
                microphone,
                allow_audio,
                &mut record,
            );
            // Priority stop is unconditional on every execution exit, before analysis/persistence.
            if let Ok(connection) = lab.connected() {
                connection.emergency_stop();
            }
            lab.acoustics.stop();
            if let Err(e) = &result {
                record.outcome = if this.cancelled.load(Ordering::SeqCst) {
                    "cancelled"
                } else {
                    "failed"
                }
                .into();
                record.uncertainties.push(e.to_string());
            }
            record.completed_ms = timestamp();
            this.phase("comparing_results","Comparing acknowledged state and acoustic evidence; no further actuation scheduled");
            let saved = (|| -> Result<()> {
                let mut state = this.state.lock().unwrap();
                feedback::interpret(&mut record, &state.results);
                let path = this.root.join(format!("{}.json", record.id));
                let mut file = fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(path)?;
                use std::io::Write;
                file.write_all(&serde_json::to_vec_pretty(&record)?)?;
                file.sync_all()?;
                state.results.push(record.clone());
                drop(state);
                lab.acoustics.feedback_result(&record)?;
                Ok(())
            })();
            this.finish(&lab, result.and(saved));
        });
        Ok(())
    }
    fn execute(
        &self,
        lab: &Laboratory,
        candidate: &Candidate,
        context: DiagnosticContext,
        microphone: String,
        allow_audio: bool,
        record: &mut ResultRecord,
    ) -> Result<()> {
        self.check_cancel()?;
        self.phase(
            "recording",
            "Starting the approved microphone capture before signal output",
        );
        let snapshot = lab.view()?.device;
        if context.simulated {
            lab.acoustics.act(
                Action::Synthetic {
                    fixture: "three".into(),
                    settings: esc_audio::Settings::default(),
                },
                context.clone(),
                &snapshot,
                false,
            )?;
        } else {
            lab.acoustics.act(
                Action::Start {
                    device: microphone,
                    settings: esc_audio::Settings::default(),
                },
                context.clone(),
                &snapshot,
                allow_audio,
            )?;
            let start = Instant::now();
            loop {
                self.check_cancel()?;
                let audio = lab.acoustics.view(&lab.view()?.device)?;
                if let Some(error) = audio.error {
                    bail!("{error}");
                }
                if audio
                    .current
                    .as_ref()
                    .is_some_and(|r| r.analysis.sample_count >= 1024)
                {
                    break;
                }
                if start.elapsed() > Duration::from_secs(4) {
                    bail!("No microphone samples arrived; no signal test was started");
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
        self.check_cancel()?;
        let mut capture_id = lab
            .acoustics
            .view(&lab.view()?.device)?
            .current
            .context("No capture")?
            .id;
        record.recording = Some(capture_id.clone());
        lab.diagnostic_startup(true, candidate.battery_disconnected)?;
        self.phase("recording","Recording the single approved bounded test. STOP immediately for unexpected movement or an instrument alarm");
        let start = Instant::now();
        let mut emitted = false;
        while start.elapsed() < Duration::from_millis(candidate.duration_ms) {
            self.check_cancel()?;
            let snapshot = lab.view()?.device;
            if !snapshot.connected {
                bail!("Controller disconnected during test");
            }
            if let Some(t) = &snapshot.telemetry {
                if [esc_core::State::Fault, esc_core::State::EmergencyStop].contains(&t.state) {
                    // The existing bounded executor ends with STOP; do not clear or resume it.
                    if start.elapsed()
                        < Duration::from_millis(candidate.duration_ms.saturating_sub(400))
                    {
                        bail!("Fault or STOP interrupted the test");
                    }
                    break;
                }
                if t.signal {
                    emitted = true;
                    record.context.signal = t.signal;
                    record.context.commanded_pulse = t.pulse_us;
                    record.context.config = t.config.clone();
                    record.context.firmware_state = format!("{:?}", t.state);
                    record.peripheral = t.peripheral.clone();
                    record.context.peripheral = t.peripheral.clone();
                }
            }
            let audio = lab.acoustics.view(&snapshot)?;
            if !context.simulated {
                if let Some(error) = audio.error {
                    bail!("Capture failed: {error}");
                }
                if !audio.listening && !audio.starting {
                    bail!("Capture stopped during physical test");
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        lab.connected()?.emergency_stop();
        if !emitted {
            bail!("No acknowledged enabled signal was observed; test was not established");
        }
        self.check_cancel()?;
        if context.simulated {
            lab.acoustics.act(
                Action::Save {
                    label: "SIMULATION coordinated experiment".into(),
                    observations: "Synthetic audio; no physical ESC observation".into(),
                },
                context.clone(),
                &snapshot,
                false,
            )?;
            let audio = lab.acoustics.view(&lab.view()?.device)?;
            capture_id = audio
                .saved
                .iter()
                .rev()
                .find(|r| {
                    r.label == "SIMULATION coordinated experiment"
                        && r.timestamp_ms >= record.started_ms
                })
                .context("Synthetic recording was not saved")?
                .id
                .clone();
            record.recording = Some(capture_id.clone());
        } else {
            // Capture a short STOP tail without scheduling any further motor command.
            let tail = Instant::now();
            while tail.elapsed() < Duration::from_millis(300) {
                self.check_cancel()?;
                thread::sleep(Duration::from_millis(20));
            }
            lab.acoustics.stop();
            let timeout = Instant::now();
            loop {
                self.check_cancel()?;
                let a = lab.acoustics.view(&lab.view()?.device)?;
                if !a.listening && !a.starting {
                    break;
                }
                if timeout.elapsed() > Duration::from_secs(3) {
                    bail!("Capture did not finish");
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
        self.phase(
            "analysing",
            "Extracting behaviour features and comparing segmentation candidates automatically",
        );
        self.wait_analysis(lab, Duration::from_secs(90))?;
        let audio = lab.acoustics.view(&lab.view()?.device)?;
        let saved = audio
            .saved
            .iter()
            .find(|r| r.id == capture_id)
            .context("Diagnostic capture was not preserved")?;
        if saved.reanalysis.is_none() {
            lab.acoustics.act(
                Action::Reanalyze {
                    id: capture_id.clone(),
                    automatic: true,
                    settings: esc_audio::Settings::default(),
                },
                context,
                &snapshot,
                false,
            )?;
            self.wait_analysis(lab, Duration::from_secs(90))?;
        }
        let audio = lab.acoustics.view(&lab.view()?.device)?;
        let saved: &Recording = audio
            .saved
            .iter()
            .find(|r| r.id == capture_id)
            .context("Recording missing after analysis")?;
        if saved.dropped_audio {
            bail!("Recording incomplete; do not infer a physical outcome");
        }
        record.analysis = Some(saved.analysis.clone());
        if let Some(s) = audio.active_session {
            record.observations = s.observations;
            record.session = Some(s.id);
        }
        record.outcome = "observed_not_physically_verified".into();
        Ok(())
    }
    pub fn is_busy(&self) -> bool {
        self.state.lock().unwrap().busy
    }
    pub fn records(&self) -> Vec<ResultRecord> {
        self.state.lock().unwrap().results.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> Laboratory {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "feedback-{}-{}-{}",
            std::process::id(),
            timestamp(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let lab = Laboratory::new(root).unwrap();
        lab.connect("simulator", false).unwrap();
        let start = Instant::now();
        while !lab.view().unwrap().workflow.setup_complete {
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(10));
        }
        let context = lab.diagnostic_context(None, "WANGCL 40A".into()).unwrap();
        lab.acoustics
            .act(
                Action::SmartStart {
                    behaviour: "nothing".into(),
                    notes: String::new(),
                },
                context,
                &lab.view().unwrap().device,
                false,
            )
            .unwrap();
        lab.investigation.begin(lab.clone()).unwrap();
        wait(&lab, Duration::from_secs(5));
        lab
    }
    fn wait(lab: &Laboratory, timeout: Duration) {
        let start = Instant::now();
        while lab.investigation.is_busy() {
            assert!(start.elapsed() < timeout);
            thread::sleep(Duration::from_millis(20));
        }
    }
    #[test]
    fn bounded_simulated_execution_captures_compares_persists_and_requires_new_approval() {
        let lab = setup();
        let candidate = lab
            .investigation
            .view(&lab)
            .unwrap()
            .plan
            .unwrap()
            .candidates[0]
            .clone();
        assert!(lab
            .investigation
            .approve(
                lab.clone(),
                candidate.key.clone(),
                false,
                true,
                String::new(),
                false
            )
            .is_err());
        lab.investigation
            .approve(lab.clone(), candidate.key, true, true, String::new(), false)
            .unwrap();
        wait(&lab, Duration::from_secs(15));
        let result = lab.investigation.records().pop().unwrap();
        assert_eq!(
            result.outcome, "observed_not_physically_verified",
            "{:?}",
            result.uncertainties
        );
        assert!(result.recording.is_some());
        assert!(result.analysis.unwrap().behaviour.is_some());
        assert!(result.peripheral.is_some());
        assert!(result.simulated);
        let snapshot = lab.view().unwrap().device.telemetry.unwrap();
        assert_eq!(snapshot.pulse_us, 1000);
        assert_eq!(snapshot.state, esc_core::State::EmergencyStop);
        lab.recover_investigation(true).unwrap();
        assert!(!lab.view().unwrap().device.telemetry.unwrap().signal);
        assert!(!lab
            .investigation
            .view(&lab)
            .unwrap()
            .plan
            .unwrap()
            .candidates
            .iter()
            .any(|c| c.id == "signal_baseline"));
        lab.disconnect().unwrap();
        let restored = Laboratory::new(lab.store.root.clone()).unwrap();
        assert_eq!(restored.investigation.records().len(), 1);
        assert!(!restored.investigation.is_busy());
        fs::remove_dir_all(&lab.store.root).unwrap();
    }
    #[test]
    fn stop_cancels_capture_and_recovery_does_not_resume_pending_work() {
        let lab = setup();
        let c = lab
            .investigation
            .view(&lab)
            .unwrap()
            .plan
            .unwrap()
            .candidates[0]
            .clone();
        lab.investigation
            .approve(lab.clone(), c.key, true, true, String::new(), false)
            .unwrap();
        lab.stop().unwrap();
        wait(&lab, Duration::from_secs(4));
        assert!(lab.recover_investigation(false).is_err());
        lab.recover_investigation(true).unwrap();
        thread::sleep(Duration::from_millis(100));
        let t = lab.view().unwrap().device.telemetry.unwrap();
        assert_eq!(t.state, esc_core::State::Disarmed);
        assert!(!t.signal);
        lab.disconnect().unwrap();
        fs::remove_dir_all(&lab.store.root).unwrap();
    }
}
