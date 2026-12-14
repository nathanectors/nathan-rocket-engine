//! Local observation service. It has no reference to a Connection or operation sender.
use crate::{
    device::Snapshot,
    store::{monotonic_ms, timestamp},
};
use anyhow::{bail, Context, Result};
use esc_audio::{Analysis, Analyzer, Comparison, Pattern, Settings};
use esc_diagnostics::{Context as DiagnosticContext, Observation, Session, TestResult};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub offset_ms: u64,
    pub timestamp_ms: u64,
    pub kind: String,
    pub description: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recording {
    #[serde(default)]
    pub reference: bool,
    #[serde(default)]
    pub acoustic_label: Option<String>,
    #[serde(default)]
    pub diagnostic_capture: bool,
    #[serde(default)]
    pub input_format: String,
    #[serde(default)]
    pub input_channels: u16,
    #[serde(default)]
    pub original_analysis: Option<Analysis>,
    #[serde(default)]
    pub original_settings: Option<Settings>,
    #[serde(default)]
    pub reanalysis: Option<esc_audio::OfflineReport>,
    pub id: String,
    pub timestamp_ms: u64,
    pub start_monotonic_ms: u64,
    pub microphone: String,
    pub simulated: bool,
    pub label: String,
    pub observations: String,
    pub context: DiagnosticContext,
    pub analysis: Analysis,
    pub events: Vec<Event>,
    pub settings: Settings,
    pub dropped_audio: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fingerprint {
    #[serde(default)]
    pub reference: bool,
    pub id: String,
    pub description: String,
    pub simulated: bool,
    pub template: Analysis,
    pub recordings: Vec<String>,
    pub meaning: String,
}
#[derive(Clone, Serialize)]
pub struct AudioView {
    pub finalizing: bool,
    pub controller_state: String,
    pub connected: bool,
    pub signal_enabled: bool,
    pub peripheral_configured: bool,
    pub fingerprints: Vec<Fingerprint>,
    pub analyzing: bool,
    pub playing: bool,
    pub automatic_finding: Option<String>,
    pub listening: bool,
    pub starting: bool,
    pub error: Option<String>,
    pub current: Option<Recording>,
    pub saved: Vec<Recording>,
    pub comparison: Option<Comparison>,
    pub patterns: Vec<Pattern>,
    pub interpretations: Vec<String>,
    pub sessions: Vec<Session>,
    pub active_session: Option<Session>,
}
#[derive(Default)]
struct Inner {
    finalizing: bool,
    analyzing: bool,
    playing: bool,
    automatic_finding: Option<String>,
    listening: bool,
    starting: bool,
    error: Option<String>,
    current: Option<Recording>,
    samples: Vec<f32>,
    comparison: Option<Comparison>,
    last_log: u64,
    seen_logs: std::collections::VecDeque<String>,
    last_device: String,
}
#[derive(Clone)]
pub struct Acoustics {
    fingerprint_lock: Arc<Mutex<()>>,
    root: PathBuf,
    inner: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<Session>>>,
    cancel_analysis: Arc<AtomicBool>,
    playback_stop: Arc<AtomicBool>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    AcousticLabel {
        id: String,
        category: String,
    },
    ClassifierSettings {
        settings: esc_audio::behaviour::Settings,
    },
    ImportMeasurements {
        text: String,
        source: String,
    },
    SmartObserve {
        milestone: String,
        confirmed: bool,
        source: String,
        notes: String,
    },
    SmartRetry {
        investigation: String,
    },
    Reanalyze {
        id: String,
        automatic: bool,
        settings: Settings,
    },
    Play {
        id: String,
    },
    StopPlayback,
    PauseAudio,
    Unexpected {
        notes: String,
    },
    StopDiagnostics,
    Start {
        device: String,
        settings: Settings,
    },
    Stop,
    Clear,
    Synthetic {
        fixture: String,
        settings: Settings,
    },
    Save {
        label: String,
        observations: String,
    },
    Delete {
        id: String,
    },
    Compare {
        left: String,
        right: String,
    },
    Label {
        id: String,
        label: String,
    },
    Mark {
        kind: String,
        notes: String,
    },
    Pattern {
        recording: String,
        name: String,
        manufacturer: String,
        model: String,
        meaning: String,
        source: String,
        verification: String,
    },
    SmartStart {
        behaviour: String,
        notes: String,
    },
    SmartResult {
        investigation: String,
        outcome: String,
        notes: String,
        source: String,
    },
    SmartResume {
        id: String,
    },
    SmartSimulation {
        scenario: esc_diagnostics::Scenario,
    },
}
#[derive(Debug, Clone, Serialize)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}
fn load<T: serde::de::DeserializeOwned>(root: &std::path::Path) -> Result<Vec<T>> {
    let mut paths = fs::read_dir(root)?
        .map(|p| p.map(|p| p.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort();
    let mut result = vec![];
    for p in paths {
        if p.extension().is_some_and(|e| e == "json") {
            result.push(serde_json::from_slice(&fs::read(p)?)?);
        }
    }
    Ok(result)
}
fn safe_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 80 || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        bail!("Invalid saved recording/session identifier");
    }
    Ok(())
}
pub(crate) fn write_new<T: Serialize>(p: PathBuf, data: &T) -> Result<()> {
    use std::io::Write;
    // Publish immutable JSON only after serialization finishes; concurrent snapshots must
    // never parse a partly-written session. Hard-link publication preserves create-new.
    let temporary = p.with_extension("pending");
    let result = (|| -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&serde_json::to_vec_pretty(data)?)?;
        file.sync_all()?;
        fs::hard_link(&temporary, &p)?;
        Ok(())
    })();
    let _ = fs::remove_file(temporary);
    result
}

fn id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!("{}-{}", timestamp(), NEXT.fetch_add(1, Ordering::Relaxed))
}
impl Acoustics {
    pub fn new(root: PathBuf) -> Result<Self> {
        for dir in ["audio", "patterns", "diagnostics", "fingerprints"] {
            fs::create_dir_all(root.join(dir))?;
        }
        Ok(Self {
            fingerprint_lock: Default::default(),
            root,
            inner: Default::default(),
            stop: Arc::new(AtomicBool::new(true)),
            active: Default::default(),
            cancel_analysis: Arc::new(AtomicBool::new(false)),
            playback_stop: Arc::new(AtomicBool::new(true)),
        })
    }
    pub fn stop_all(&self) {
        self.stop();
        self.cancel_analysis.store(true, Ordering::Relaxed);
        self.playback_stop.store(true, Ordering::Relaxed);
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    fn sessions(&self) -> Result<Vec<Session>> {
        let all: Vec<Session> = load(&self.root.join("diagnostics"))?;
        let mut latest: Vec<Session> = vec![];
        for s in all {
            latest.retain(|p| p.id != s.id);
            latest.push(s);
        }
        Ok(latest)
    }
    fn persist_session(&self, session: &Session) -> Result<()> {
        write_new(
            self.root.join("diagnostics").join(format!("{}.json", id())),
            session,
        )
    }
    fn observe(&self, s: &Snapshot) {
        let mut inner = self.inner.lock().unwrap();
        if inner.current.is_none() {
            return;
        }
        let device = format!("{}:{}:{:?}", s.connected, s.target, s.error);
        if device != inner.last_device {
            inner.last_device = device;
            Self::event(
                &mut inner,
                "connection",
                format!(
                    "Controller connected: {}; target {}; error {:?}",
                    s.connected, s.target, s.error
                ),
            );
        }
        let last = inner.last_log;
        for log in s.history.iter().filter(|l| l.monotonic_ms >= last) {
            let key = format!(
                "{}:{}:{:?}:{}",
                log.monotonic_ms,
                log.category,
                log.response.as_ref().and_then(|r| r.id),
                log.message
            );
            if inner.seen_logs.contains(&key) {
                continue;
            }
            inner.seen_logs.push_back(key);
            if inner.seen_logs.len() > 400 {
                inner.seen_logs.pop_front();
            }
            inner.last_log = inner.last_log.max(log.monotonic_ms);
            if let Some(recording) = inner.current.as_mut() {
                if log.monotonic_ms >= recording.start_monotonic_ms && recording.events.len() < 1000
                {
                    recording.events.push(Event {
                        offset_ms: log.monotonic_ms - recording.start_monotonic_ms,
                        timestamp_ms: log.timestamp_ms,
                        kind: log.category.clone(),
                        description: log.message.clone(),
                    });
                }
            }
        }
        if let Some(t) = &s.telemetry {
            let key = format!("{}:{:?}:{}", t.signal, t.state, t.config.frequency);
            let old = inner
                .current
                .as_ref()
                .and_then(|r| r.events.iter().rev().find(|e| e.kind == "firmware_state"))
                .map(|e| e.description.clone());
            if old.as_deref() != Some(&key) {
                Self::event(&mut inner, "firmware_state", key);
            }
        }
    }
    fn collect_live(&self, s: &Snapshot) -> Result<()> {
        let mut guard = self.active.lock().unwrap();
        let Some(session) = guard.as_mut().filter(|s| s.running) else {
            return Ok(());
        };
        if session.model_simulation {
            return Ok(());
        }
        let mut new_events = Vec::new();
        for log in s
            .history
            .iter()
            .filter(|l| l.timestamp_ms >= session.started_ms)
        {
            let description = format!("{} {:?}", log.message, log.response);
            if !session.timeline.iter().any(|e| {
                e.timestamp_ms == log.timestamp_ms
                    && e.kind == log.category
                    && e.description == description
            }) {
                new_events.push(esc_diagnostics::TimelineEvent {
                    timestamp_ms: log.timestamp_ms,
                    kind: log.category.clone(),
                    description,
                    clock: "host-observed; not calibrated electrical latency".into(),
                });
            }
        }
        let status = format!(
            "connected={}; target={}; telemetry={:?}",
            s.connected,
            s.target,
            s.telemetry
                .as_ref()
                .map(|t| (&t.state, t.signal, t.pulse_us, &t.peripheral))
        );
        if session
            .timeline
            .iter()
            .rev()
            .find(|e| e.kind == "peripheral")
            .is_none_or(|e| e.description != status)
        {
            new_events.push(esc_diagnostics::TimelineEvent {
                timestamp_ms: timestamp(),
                kind: "peripheral".into(),
                description: status,
                clock: "host observed".into(),
            });
        }
        let events_changed = !new_events.is_empty();
        session.timeline.extend(new_events);
        if session.timeline.len() > 2000 {
            session.timeline.drain(..session.timeline.len() - 2000);
        }
        if events_changed {
            self.persist_session(session)?;
        }
        let mut context = session.context.clone();
        context.identity_scope = format!(
            "unknown-{}-{}-{}",
            std::process::id(),
            crate::store::process_started_ms(),
            s.connection_id
        );
        let new_connection = context.identity_scope != session.context.identity_scope;
        context.connected = s.connected;
        context.compatible = s.device.as_ref().is_some_and(|d| {
            d.protocol_version == esc_protocol::VERSION && d.chip == "esp32-xtensa"
        });
        context.device_id = s.device.as_ref().and_then(|d| d.device_id.clone());
        if let Some(caps) = &s.device {
            context.firmware = format!(
                "{}:{}:{}",
                caps.firmware_version, caps.build_timestamp, caps.git_commit
            );
        }
        context.peripheral = s.telemetry.as_ref().and_then(|t| t.peripheral.clone());
        context.saved_checks.retain(|o|!matches!(o,Observation::Measurement{sensor,..} if (sensor.starts_with("GPIO34 MCPWM capture") || sensor.starts_with("GPIO32 MCPWM capture"))));
        context
            .saved_checks
            .extend(crate::device::loopback_measurements(s));
        if let Some(t) = &s.telemetry {
            context.commanded_pulse = t.pulse_us;
            context.config = t.config.clone();
            context.signal = t.signal;
            context.firmware_state = format!("{:?}", t.state);
        }
        let changed = context.scope() != session.context.scope();
        if changed {
            session.history.push(session.context.clone());
            session
                .archived_observations
                .append(&mut session.observations);
        }
        if new_connection && !changed {
            Self::archive_live_checks(session);
        }
        let significant = new_connection
            || changed
            || context.connected != session.context.connected
            || context.signal != session.context.signal
            || context.firmware_state != session.context.firmware_state;
        session.context = context;
        session.report =
            esc_diagnostics::evaluate(&session.context, &session.observations, &session.results);
        if significant {
            session.modified_ms = timestamp();
            self.persist_session(session)?;
        }
        Ok(())
    }
    fn archive_live_checks(session: &mut Session) {
        let mut retained = vec![];
        for observation in session.observations.drain(..) {
            if matches!(&observation,Observation::ExternalCheck{milestone,..} if ["acceptance","arming","rotation"].contains(&milestone.as_str()))
            {
                session.archived_observations.push(observation);
            } else {
                retained.push(observation);
            }
        }
        session.observations = retained;
    }
    pub fn profile_saved(&self, config: &esc_core::config::Config) -> Result<()> {
        let mut guard = self.active.lock().unwrap();
        if let Some(s) = guard.as_mut().filter(|s| !s.model_simulation) {
            let mut expected = config.clone();
            expected.selected = false;
            let mut actual = s.context.config.clone();
            actual.selected = false;
            if expected == actual {
                s.context.working_saved = true;
                s.report = esc_diagnostics::evaluate(&s.context, &s.observations, &s.results);
                s.modified_ms = timestamp();
                self.persist_session(s)?;
            }
        }
        Ok(())
    }
    fn event(inner: &mut Inner, kind: &str, description: String) {
        if let Some(r) = &mut inner.current {
            if r.events.len() < 1000 {
                r.events.push(Event {
                    offset_ms: monotonic_ms().saturating_sub(r.start_monotonic_ms),
                    timestamp_ms: timestamp(),
                    kind: kind.into(),
                    description,
                });
            }
        }
    }
    fn fingerprints(&self, recordings: &[Recording]) -> Result<Vec<Fingerprint>> {
        let _catalog_guard = self.fingerprint_lock.lock().unwrap();
        let mut catalog: Vec<Fingerprint> = load(&self.root.join("fingerprints"))?;
        for recording in recordings {
            let Some(content_id) = esc_audio::fingerprint(&recording.analysis) else {
                continue;
            };
            if catalog.iter().any(|f| f.recordings.contains(&recording.id)) {
                continue;
            }
            let matched = catalog.iter_mut().find(|f| {
                f.simulated == recording.simulated
                    && f.reference == recording.reference
                    && esc_audio::compare(&f.template, &recording.analysis).similar
            });
            let fingerprint = if let Some(f) = matched {
                f.recordings.push(recording.id.clone());
                f.clone()
            } else {
                let fingerprint = Fingerprint {
                    reference: recording.reference,
                    id: format!(
                        "{}-{content_id}",
                        if recording.reference {
                            "reference"
                        } else if recording.simulated {
                            "sim"
                        } else {
                            "physical"
                        }
                    ),
                    description: format!(
                        "{} tones · {} · repeat {:?}",
                        recording.analysis.beeps.len(),
                        recording.analysis.trend,
                        recording.analysis.repeating_unit
                    ),
                    simulated: recording.simulated,
                    template: recording.analysis.clone(),
                    recordings: vec![recording.id.clone()],
                    meaning: "Unknown; fingerprint is not an ESC error code or arming evidence"
                        .into(),
                };
                catalog.push(fingerprint.clone());
                fingerprint
            };
            let path = self
                .root
                .join("fingerprints")
                .join(format!("{}.json", fingerprint.id));
            let temp = path.with_extension("tmp");
            fs::write(&temp, serde_json::to_vec_pretty(&fingerprint)?)?;
            fs::rename(temp, path)?;
        }
        Ok(catalog)
    }
    pub fn view(&self, s: &Snapshot) -> Result<AudioView> {
        self.observe(s);
        self.collect_live(s)?;
        let patterns: Vec<Pattern> = load(&self.root.join("patterns"))?;
        // Library reads and pattern matching must not hold the capture worker's lock.
        let (
            listening,
            starting,
            error,
            current,
            comparison,
            analyzing,
            playing,
            automatic_finding,
        ) = {
            let inner = self.inner.lock().unwrap();
            (
                inner.listening,
                inner.starting,
                inner.error.clone(),
                inner.current.clone(),
                inner.comparison.clone(),
                inner.analyzing,
                inner.playing,
                inner.automatic_finding.clone(),
            )
        };
        let interpretations = current
            .as_ref()
            .map(|r| {
                patterns
                    .iter()
                    .filter(|p| p.matches(&r.analysis))
                    .map(|p| {
                        p.interpretation(
                            r.context.esc_model.split_whitespace().next().unwrap_or(""),
                            &r.context.esc_model,
                            &r.analysis,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let saved: Vec<Recording> = load(&self.root.join("audio"))?;
        let fingerprints = self.fingerprints(&saved)?;
        Ok(AudioView {
            finalizing: self.inner.lock().unwrap().finalizing,
            controller_state: s
                .telemetry
                .as_ref()
                .map(|t| format!("{:?}", t.state))
                .unwrap_or_else(|| "Unknown".into()),
            connected: s.connected,
            signal_enabled: s.telemetry.as_ref().is_some_and(|t| t.signal),
            peripheral_configured: s.telemetry.as_ref().is_some_and(|t| {
                t.peripheral
                    .as_ref()
                    .is_some_and(|p| p.matches(&t.config, t.signal, t.pulse_us))
            }),
            fingerprints,
            analyzing,
            playing,
            automatic_finding,
            listening,
            starting,
            error,
            current,
            saved: load(&self.root.join("audio"))?,
            comparison,
            patterns,
            interpretations,
            sessions: self.sessions()?,
            active_session: self.active.lock().unwrap().clone(),
        })
    }
    fn recording(
        context: DiagnosticContext,
        microphone: String,
        settings: Settings,
        simulated: bool,
    ) -> Recording {
        Recording {
            reference: false,
            acoustic_label: None,
            diagnostic_capture: false,
            input_format: String::new(),
            input_channels: 1,
            original_analysis: None,
            original_settings: None,
            reanalysis: None,
            id: id(),
            timestamp_ms: timestamp(),
            start_monotonic_ms: monotonic_ms(),
            microphone,
            simulated: simulated || context.simulated,
            label: String::new(),
            observations: String::new(),
            context,
            analysis: Analysis::default(),
            events: vec![],
            settings,
            dropped_audio: false,
        }
    }
    pub fn act(
        &self,
        action: Action,
        context: DiagnosticContext,
        snapshot: &Snapshot,
        allow_microphone: bool,
    ) -> Result<()> {
        match action {
            Action::AcousticLabel { id, category } => {
                safe_id(&id)?;
                if self.inner.lock().unwrap().analyzing {
                    bail!("Wait for analysis before labelling");
                }
                if ![
                    "beeping",
                    "twitching",
                    "smooth_rotation",
                    "background_noise",
                    "unknown",
                ]
                .contains(&category.as_str())
                {
                    bail!("Choose a supported acoustic label");
                }
                let path = self.root.join("audio").join(format!("{id}.json"));
                if !path.exists() {
                    let inner = self.inner.lock().unwrap();
                    if inner.listening || inner.starting || inner.finalizing || inner.playing {
                        bail!("Stop capture and playback before labelling");
                    }
                    let recording = inner
                        .current
                        .as_ref()
                        .filter(|r| r.id == id)
                        .context("Recording not found")?;
                    fs::write(
                        self.root.join("audio").join(format!("{id}.wav")),
                        esc_audio::wav(&inner.samples, recording.analysis.sample_rate)
                            .map_err(anyhow::Error::msg)?,
                    )?;
                    write_new(path.clone(), recording)?;
                }
                let mut recording: Recording = serde_json::from_slice(&fs::read(&path)?)?;
                recording.acoustic_label = Some(category);
                let temp = path.with_extension("tmp");
                fs::write(&temp, serde_json::to_vec_pretty(&recording)?)?;
                fs::rename(temp, path)?;
                let mut inner = self.inner.lock().unwrap();
                if inner.current.as_ref().is_some_and(|r| r.id == id) {
                    inner.current = Some(recording);
                }
            }
            Action::ClassifierSettings { settings } => {
                settings.validate().map_err(anyhow::Error::msg)?;
                let path = self.root.join("classifier-settings.json");
                let temp = path.with_extension("tmp");
                fs::write(&temp, serde_json::to_vec_pretty(&settings)?)?;
                fs::rename(temp, path)?;
                let current = self
                    .inner
                    .lock()
                    .unwrap()
                    .current
                    .as_ref()
                    .map(|r| r.id.clone());
                if let Some(id) = current {
                    let stored = self.root.join("audio").join(format!("{id}.json")).exists();
                    self.reanalyze(
                        if stored { id } else { String::new() },
                        true,
                        Settings::default(),
                    )?;
                }
            }

            Action::ImportMeasurements { text, source } => {
                let imported = esc_diagnostics::measurements::csv(&text, &source)
                    .map_err(anyhow::Error::msg)?;
                let mut guard = self.active.lock().unwrap();
                let session = guard
                    .as_mut()
                    .context("Start investigation before importing measurements")?;
                if session.context.simulated != context.simulated {
                    bail!("Measurement scope changed");
                }
                let path = self
                    .root
                    .join("diagnostics")
                    .join(format!("{}-measurement.csv", id()));
                fs::write(path, &text)?;
                session.observations.extend(imported.observations);
                session.timeline.push(esc_diagnostics::TimelineEvent {
                    timestamp_ms: timestamp(),
                    kind: "instrument_import".into(),
                    description: format!(
                        "{source}: {}. {}",
                        imported.clock,
                        imported.notes.join("; ")
                    ),
                    clock: "host import time; instrument alignment unknown".into(),
                });
                session.report = esc_diagnostics::evaluate(
                    &session.context,
                    &session.observations,
                    &session.results,
                );
                session.modified_ms = timestamp();
                self.persist_session(session)?;
            }

            Action::PauseAudio => self.stop_all(),
            Action::Unexpected { notes } => {
                if notes.len() > 4000 {
                    bail!("Keep observations concise");
                }
                let mut guard = self.active.lock().unwrap();
                if let Some(session) = guard.as_mut() {
                    session.observations.push(Observation::Operator {
                        behaviour: "twitching".into(),
                        notes,
                    });
                    session.report = esc_diagnostics::evaluate(
                        &context,
                        &session.observations,
                        &session.results,
                    );
                    self.persist_session(session)?;
                }
            }
            Action::Reanalyze {
                id,
                automatic,
                settings,
            } => self.reanalyze(id, automatic, settings)?,
            Action::Play { id } => {
                if !allow_microphone {
                    bail!("Playback devices are disabled in automated UI tests");
                }
                self.play(id)?;
            }
            Action::StopPlayback => self.playback_stop.store(true, Ordering::Relaxed),
            Action::StopDiagnostics => {
                if let Some(session) = self.active.lock().unwrap().as_mut() {
                    session.running = false;
                    session.modified_ms = timestamp();
                    self.persist_session(session)?;
                }
                self.stop();
                self.cancel_analysis.store(true, Ordering::Relaxed);
                self.playback_stop.store(true, Ordering::Relaxed);
            }
            Action::Stop => self.stop(),
            Action::Clear => {
                let mut i = self.inner.lock().unwrap();
                if i.listening || i.starting || i.analyzing || i.finalizing || i.playing {
                    bail!("Stop listening before clearing results");
                }
                i.current = None;
                i.samples.clear();
                i.comparison = None;
                i.error = None;
            }
            Action::Start { device, settings } => {
                settings.validate().map_err(anyhow::Error::msg)?;
                if !allow_microphone {
                    bail!("Microphone access is disabled in simulator UI tests; choose synthetic audio.");
                }
                self.start(device, settings, context)?;
            }
            Action::Synthetic { fixture, settings } => {
                if ![
                    "quiet-short",
                    "single",
                    "three",
                    "three-long",
                    "warning",
                    "ascending",
                    "descending",
                    "noise",
                    "silence",
                    "overlap",
                    "vibration",
                ]
                .contains(&fixture.as_str())
                {
                    bail!("Choose a supported synthetic audio fixture");
                }
                let mut i = self.inner.lock().unwrap();
                if i.listening || i.starting || i.analyzing || i.finalizing || i.playing {
                    bail!("Stop listening before loading synthetic audio");
                }
                let mut analyzer =
                    Analyzer::new(48000, settings.clone()).map_err(anyhow::Error::msg)?;
                i.samples = esc_audio::fixture(&fixture, 48000);
                analyzer.push(&i.samples);
                analyzer.finish();
                let mut r = Self::recording(
                    context,
                    "Synthetic audio — no microphone".into(),
                    settings,
                    true,
                );
                r.analysis = analyzer.analysis();
                r.label = format!("Synthetic {fixture}");
                i.current = Some(r);
                i.error = None;
                Self::event(
                    &mut i,
                    "synthetic",
                    "Synthetic audio fixture; timeline is illustrative, not hardware correlation"
                        .into(),
                );
            }
            Action::Save {
                label,
                observations,
            } => {
                if label.trim().is_empty() || label.len() > 120 || observations.len() > 4000 {
                    bail!("Enter a short recording label and observations");
                }
                let i = self.inner.lock().unwrap();
                if i.listening || i.starting || i.analyzing || i.finalizing || i.playing {
                    bail!("Stop listening before saving");
                }
                let mut r = i
                    .current
                    .clone()
                    .context("Listen or generate synthetic audio first")?;
                r.id = id();
                r.label = label;
                r.observations = observations;
                let bytes = esc_audio::wav(&i.samples, r.analysis.sample_rate)
                    .map_err(anyhow::Error::msg)?;
                fs::write(self.root.join("audio").join(format!("{}.wav", r.id)), bytes)?;
                write_new(self.root.join("audio").join(format!("{}.json", r.id)), &r)?;
                drop(i);
                let previous: Vec<Recording> = load(&self.root.join("audio"))?;
                if let Some(before) = previous.iter().rev().find(|before| {
                    before.id != r.id
                        && before.context.scope() == r.context.scope()
                        && before.simulated == r.simulated
                }) {
                    self.inner.lock().unwrap().comparison =
                        Some(esc_audio::compare(&before.analysis, &r.analysis));
                }
                self.add_recording_to_session(&r)?;
            }
            Action::Delete { id } => {
                if self.inner.lock().unwrap().analyzing {
                    bail!("Stop analysis before deleting recordings");
                }
                safe_id(&id)?;
                for ext in ["json", "wav"] {
                    let path = self.root.join("audio").join(format!("{id}.{ext}"));
                    if path.exists() {
                        fs::remove_file(path)?;
                    }
                }
            }
            Action::Compare { left, right } => {
                let saved: Vec<Recording> = load(&self.root.join("audio"))?;
                let a = saved
                    .iter()
                    .find(|r| r.id == left)
                    .context("Choose the first saved recording")?;
                let b = saved
                    .iter()
                    .find(|r| r.id == right)
                    .context("Choose the second saved recording")?;
                self.inner.lock().unwrap().comparison =
                    Some(esc_audio::compare(&a.analysis, &b.analysis));
            }
            Action::Label { id, label } => {
                safe_id(&id)?;
                if label.trim().is_empty() || label.len() > 120 {
                    bail!("Enter a short label");
                }
                let path = self.root.join("audio").join(format!("{id}.json"));
                let mut r: Recording = serde_json::from_slice(&fs::read(&path)?)?;
                r.label = label;
                let temp = path.with_extension("tmp");
                fs::write(&temp, serde_json::to_vec_pretty(&r)?)?;
                fs::rename(temp, path)?;
            }
            Action::Mark { kind, notes } => {
                if !["esc_power_connected", "operator_observation"].contains(&kind.as_str())
                    || notes.trim().is_empty()
                    || notes.len() > 4000
                {
                    bail!(
                        "Record an observation or an operator-marked power connection, with notes"
                    );
                }
                if let Some(session) = self.active.lock().unwrap().as_mut() {
                    session.timeline.push(esc_diagnostics::TimelineEvent {
                        timestamp_ms: timestamp(),
                        kind: kind.clone(),
                        description: notes.clone(),
                        clock: "operator marked on host; not measured battery connection time"
                            .into(),
                    });
                    session.observations.push(Observation::Operator {
                        behaviour: kind.clone(),
                        notes: notes.clone(),
                    });
                    session.report = esc_diagnostics::evaluate(
                        &session.context,
                        &session.observations,
                        &session.results,
                    );
                    self.persist_session(session)?;
                }
                Self::event(
                    &mut self.inner.lock().unwrap(),
                    &kind,
                    format!("Operator reported: {notes}"),
                );
            }
            Action::Pattern {
                recording,
                name,
                manufacturer,
                model,
                meaning,
                source,
                verification,
            } => {
                if name.trim().is_empty()
                    || [&name, &manufacturer, &model, &meaning, &source]
                        .iter()
                        .any(|v| v.len() > 2000)
                    || !["documented", "experimental", "user_labelled", "verified"]
                        .contains(&verification.as_str())
                {
                    bail!("Enter bounded pattern information and a verification status");
                }
                if ["documented", "verified"].contains(&verification.as_str())
                    && (source.trim().is_empty()
                        || manufacturer.trim().is_empty()
                        || model.trim().is_empty())
                {
                    bail!("Confirmed interpretations need an applicable manufacturer/model and reliable source reference");
                }
                let saved: Vec<Recording> = load(&self.root.join("audio"))?;
                let r = saved
                    .iter()
                    .find(|r| r.id == recording)
                    .context("Choose a saved recording")?;
                if r.analysis.beeps.is_empty() {
                    bail!("A tonal sequence is needed for a beep pattern");
                }
                if r.simulated && ["documented", "verified"].contains(&verification.as_str()) {
                    bail!("Synthetic or simulated recordings cannot establish a confirmed physical meaning");
                }
                let p = Pattern {
                    manufacturer,
                    model,
                    name,
                    count: r.analysis.beeps.len(),
                    minimum_hz: r
                        .analysis
                        .beeps
                        .iter()
                        .map(|b| b.frequency_hz * 0.85)
                        .fold(f32::INFINITY, f32::min),
                    maximum_hz: r
                        .analysis
                        .beeps
                        .iter()
                        .map(|b| b.frequency_hz * 1.15)
                        .fold(0., f32::max),
                    short_ms: [30., r.settings.long_beep_ms],
                    long_ms: [r.settings.long_beep_ms, 10000.],
                    repetition: format!("{:?}", r.analysis.repeating_unit),
                    meaning,
                    source,
                    verification,
                    example: r.analysis.clone(),
                };
                write_new(
                    self.root.join("patterns").join(format!("{}.json", id())),
                    &p,
                )?;
            }
            Action::SmartObserve {
                milestone,
                confirmed,
                source,
                notes,
            } => {
                if !["signal", "acceptance", "arming", "rotation"].contains(&milestone.as_str())
                    || source.trim().is_empty()
                    || source.len() > 2000
                    || notes.len() > 4000
                {
                    bail!("Record the independent observation and its source; a firmware ACK or beep is insufficient");
                }
                let mut guard = self.active.lock().unwrap();
                let session = guard.as_mut().context("Start diagnostics first")?;
                if session.context.scope() != context.scope() {
                    bail!("Device/configuration changed; start diagnostics again");
                }
                session.observations.push(Observation::ExternalCheck {
                    milestone,
                    confirmed,
                    source,
                    notes,
                });
                session.report =
                    esc_diagnostics::evaluate(&context, &session.observations, &session.results);
                session.modified_ms = timestamp();
                self.persist_session(session)?;
            }
            Action::SmartRetry { investigation } => {
                let mut guard = self.active.lock().unwrap();
                let session = guard.as_mut().context("Start diagnostics first")?;
                session.results.retain(|r| r.investigation != investigation);
                session.report =
                    esc_diagnostics::evaluate(&context, &session.observations, &session.results);
                self.persist_session(session)?;
            }
            Action::SmartStart { behaviour, notes } => {
                if notes.len() > 4000 || behaviour.len() > 120 {
                    bail!("Keep observations concise");
                }
                let mut observations = vec![Observation::Operator { behaviour, notes }];
                let saved: Vec<Recording> = load(&self.root.join("audio"))?;
                for r in saved.iter().filter(|r| {
                    !r.reference
                        && r.context.scope() == context.scope()
                        && r.simulated == context.simulated
                }) {
                    observations.push(Self::acoustic_observation(r));
                }
                for experiment in &context.experiment_history {
                    observations.push(Observation::Operator {
                        behaviour: "historical_experiment".into(),
                        notes: format!(
                            "Historical experiment, applicability not verified: {experiment}"
                        ),
                    });
                }
                let mut results = vec![];
                for session in self.sessions()? {
                    for result in session.results {
                        if result.scope == context.scope() && result.simulated == context.simulated
                        {
                            results.retain(|old: &TestResult| {
                                old.investigation != result.investigation
                            });
                            results.push(result);
                        }
                    }
                }
                let report = esc_diagnostics::evaluate(&context, &observations, &results);
                let now = timestamp();
                let session = Session {
                    timeline: vec![],
                    model_simulation: false,
                    candidate_trials: vec![],
                    running: true,
                    id: id(),
                    started_ms: now,
                    modified_ms: now,
                    context,
                    observations,
                    results,
                    report,
                    history: vec![],
                    archived_observations: vec![],
                };
                self.persist_session(&session)?;
                *self.active.lock().unwrap() = Some(session);
                let candidate = saved
                    .iter()
                    .rev()
                    .find(|r| r.analysis.beeps.is_empty() || r.analysis.sample_count == 0)
                    .map(|r| r.id.clone());
                if let Some(id) = candidate {
                    if !self.inner.lock().unwrap().analyzing {
                        self.reanalyze(id, true, Settings::default())?;
                    }
                }
            }
            Action::SmartResult {
                investigation,
                outcome,
                notes,
                source,
            } => {
                if !["supports", "contradicts", "inconclusive"].contains(&outcome.as_str())
                    || notes.trim().is_empty()
                    || notes.len() > 4000
                    || source.trim().is_empty()
                    || source.len() > 2000
                {
                    bail!("Record the result, actual evidence and its reference; inconclusive checks remain outstanding");
                }
                let mut guard = self.active.lock().unwrap();
                let session = guard
                    .as_mut()
                    .context("Start or resume Smart Configure first")?;
                if !session
                    .report
                    .proposals
                    .iter()
                    .any(|p| p.id == investigation)
                {
                    bail!("Choose an outstanding investigation");
                }
                if session.context.scope() != context.scope() {
                    bail!("Device or configuration changed; resume the session to review its scope first");
                }
                session.results.push(TestResult {
                    investigation,
                    scope: context.scope(),
                    outcome,
                    notes,
                    source,
                    simulated: context.simulated,
                    timestamp_ms: timestamp(),
                });
                session.modified_ms = timestamp();
                session.report =
                    esc_diagnostics::evaluate(&context, &session.observations, &session.results);
                self.persist_session(session)?;
            }
            Action::SmartResume { id } => {
                safe_id(&id)?;
                let mut session = self
                    .sessions()?
                    .into_iter()
                    .find(|s| s.id == id)
                    .context("Diagnostic session not found")?;
                if session.context.identity_scope != context.identity_scope
                    && session.context.scope() == context.scope()
                {
                    Self::archive_live_checks(&mut session);
                }
                if session.model_simulation && !context.simulated {
                    bail!("Synthetic sessions cannot be resumed as physical evidence");
                }
                if session.context.scope() != context.scope() {
                    session.history.push(session.context.clone());
                    session
                        .archived_observations
                        .append(&mut session.observations);
                }
                session.running = true;
                session.context = context;
                session.report = esc_diagnostics::evaluate(
                    &session.context,
                    &session.observations,
                    &session.results,
                );
                session.modified_ms = timestamp();
                self.persist_session(&session)?;
                *self.active.lock().unwrap() = Some(session);
            }
            Action::SmartSimulation { scenario } => {
                if !context.simulated {
                    bail!(
                        "Automatic diagnostic loops are available only with a connected simulator"
                    );
                }
                let mut session = esc_diagnostics::simulate(context, scenario);
                session.id = id();
                session.started_ms = timestamp();
                session.modified_ms = timestamp();
                for result in &mut session.results {
                    result.timestamp_ms = session.modified_ms;
                }
                self.persist_session(&session)?;
                *self.active.lock().unwrap() = Some(session);
            }
        }
        self.observe(snapshot);
        Ok(())
    }
    fn classifier_settings(&self) -> Result<esc_audio::behaviour::Settings> {
        let path = self.root.join("classifier-settings.json");
        if path.exists() {
            Ok(serde_json::from_slice(&fs::read(path)?)?)
        } else {
            Ok(Default::default())
        }
    }
    fn labelled_examples(
        &self,
        recording: &Recording,
    ) -> Result<Vec<(String, String, esc_audio::behaviour::Features)>> {
        let saved: Vec<Recording> = load(&self.root.join("audio"))?;
        Ok(saved
            .into_iter()
            .filter(|r| r.id != recording.id && (r.reference || r.simulated == recording.simulated))
            .filter_map(|r| Some((r.id, r.acoustic_label?, r.analysis.behaviour?.features)))
            .collect())
    }
    pub fn import_reference(
        &self,
        bytes: &[u8],
        source: String,
        context: DiagnosticContext,
    ) -> Result<String> {
        if bytes.len() > 50_000_000 || source.len() > 500 {
            bail!("Import a WAV of at most 60 seconds / 50 MB");
        }
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.listening || inner.starting || inner.analyzing {
                bail!("Stop capture and analysis before importing an example");
            }
            inner.analyzing = true;
        }
        self.cancel_analysis.store(false, Ordering::Relaxed);
        let result = (|| -> Result<String> {
            let (samples, rate) = esc_audio::decode_wav(bytes).map_err(anyhow::Error::msg)?;
            let report = esc_audio::optimize_with_cancel(&samples, rate, &self.cancel_analysis)
                .map_err(anyhow::Error::msg)?;
            let mut recording = Self::recording(
                context,
                "Imported reference WAV; source and behaviour are operator supplied".into(),
                report.settings.clone(),
                false,
            );
            recording.reference = true;
            recording.label = source;
            recording.analysis = report.analysis.clone();
            recording.reanalysis = Some(report);
            fs::write(
                self.root
                    .join("audio")
                    .join(format!("{}.wav", recording.id)),
                esc_audio::wav(&samples, rate).map_err(anyhow::Error::msg)?,
            )?;
            write_new(
                self.root
                    .join("audio")
                    .join(format!("{}.json", recording.id)),
                &recording,
            )?;
            let mut inner = self.inner.lock().unwrap();
            inner.current = Some(recording.clone());
            inner.samples = samples;
            Ok(recording.id)
        })();
        self.inner.lock().unwrap().analyzing = false;
        result
    }
    pub fn feedback_result(&self, result: &esc_diagnostics::feedback::ResultRecord) -> Result<()> {
        if let Some(session) = self.active.lock().unwrap().as_mut() {
            if session.context.scope() == result.context.scope() {
                session.observations.push(Observation::Operator {
                    behaviour: "experimental_feedback".into(),
                    notes: format!(
                        "Experiment {}: {}; {}",
                        result.id,
                        result.outcome,
                        result.interpretation.join("; ")
                    ),
                });
                session.timeline.push(esc_diagnostics::TimelineEvent {
                    timestamp_ms: result.completed_ms,
                    kind: "experiment_result".into(),
                    description: format!("{}: {}", result.id, result.outcome),
                    clock: "host observed; microphone sample alignment only".into(),
                });
                session.report = esc_diagnostics::evaluate(
                    &session.context,
                    &session.observations,
                    &session.results,
                );
                self.persist_session(session)?;
            }
        }
        Ok(())
    }
    fn acoustic_observation(r: &Recording) -> Observation {
        Observation::Acoustic {
            recording: r.id.clone(),
            analysis: r.analysis.clone(),
            simulated: r.simulated,
            related_events: r
                .events
                .iter()
                .map(|e| format!("{} ms: {}", e.offset_ms, e.description))
                .collect(),
        }
    }
    fn add_recording_to_session(&self, r: &Recording) -> Result<()> {
        let mut guard = self.active.lock().unwrap();
        if let Some(session) = guard.as_mut() {
            if r.context.scope() == session.context.scope()
                && r.simulated == session.context.simulated
            {
                session.observations.retain(
                    |o| !matches!(o,Observation::Acoustic{recording,..} if recording==&r.id),
                );
                session.observations.push(Self::acoustic_observation(r));
                let kind = format!("acoustic:{}", r.id);
                session.timeline.retain(|event| event.kind != kind);
                for beep in &r.analysis.beeps {
                    session.timeline.push(esc_diagnostics::TimelineEvent {
                        timestamp_ms: r.timestamp_ms.saturating_add(beep.start_ms as u64),
                        kind: kind.clone(),
                        description: format!(
                            "{} Hz tone for {} ms; {} — meaning unknown",
                            beep.frequency_hz,
                            beep.duration_ms,
                            esc_audio::fingerprint(&r.analysis).unwrap_or_default()
                        ),
                        clock: "capture host epoch + sample offset; no calibrated ESC latency"
                            .into(),
                    });
                }
                session.timeline.sort_by_key(|event| event.timestamp_ms);

                session.report = esc_diagnostics::evaluate(
                    &session.context,
                    &session.observations,
                    &session.results,
                );
                session.modified_ms = timestamp();
                self.persist_session(session)?;
            }
        }
        Ok(())
    }
    fn audio_data(&self, id: &str) -> Result<(Vec<f32>, Recording)> {
        if id.is_empty() {
            let i = self.inner.lock().unwrap();
            if i.listening || i.starting {
                bail!("Stop listening before playback or offline analysis");
            }
            Ok((
                i.samples.clone(),
                i.current
                    .clone()
                    .context("Capture or select a recording first")?,
            ))
        } else {
            safe_id(id)?;
            let r: Recording = serde_json::from_slice(&fs::read(
                self.root.join("audio").join(format!("{id}.json")),
            )?)?;
            let (samples, rate) = esc_audio::decode_wav(&fs::read(
                self.root.join("audio").join(format!("{id}.wav")),
            )?)
            .map_err(anyhow::Error::msg)?;
            if rate != r.analysis.sample_rate {
                bail!("WAV rate differs from recording metadata");
            }
            Ok((samples, r))
        }
    }
    fn reanalyze(&self, id: String, automatic: bool, settings: Settings) -> Result<()> {
        settings.validate().map_err(anyhow::Error::msg)?;
        {
            let mut i = self.inner.lock().unwrap();
            if i.analyzing {
                bail!("Analysis is already running");
            }
            i.analyzing = true;
            i.error = None;
        }
        self.cancel_analysis.store(false, Ordering::Relaxed);
        let this = self.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<()> {
                let (samples, mut r) = this.audio_data(&id)?;
                let report = if automatic {
                    esc_audio::optimize_with_cancel(
                        &samples,
                        r.analysis.sample_rate,
                        &this.cancel_analysis,
                    )
                    .map_err(anyhow::Error::msg)?
                } else {
                    let analysis = esc_audio::analyze_with_cancel(
                        &samples,
                        r.analysis.sample_rate,
                        settings.clone(),
                        &this.cancel_analysis,
                    )
                    .map_err(anyhow::Error::msg)?;
                    esc_audio::OfflineReport {analysis,settings,candidates:vec![],finding:"Manual software-only reanalysis; inspect playback to check detected segments".into()}
                };
                if this.cancel_analysis.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let mut report = report;
                let behaviour_settings = this.classifier_settings()?;
                let mut classification = esc_audio::behaviour::classify(
                    &samples,
                    r.analysis.sample_rate,
                    &report.analysis,
                    &behaviour_settings,
                    &this.cancel_analysis,
                )
                .map_err(anyhow::Error::msg)?;
                let examples = this.labelled_examples(&r)?;
                esc_audio::behaviour::learn(&mut classification, &examples);
                report.analysis.behaviour = Some(Box::new(classification));
                r.original_analysis
                    .get_or_insert_with(|| r.analysis.clone());
                r.original_settings
                    .get_or_insert_with(|| r.settings.clone());
                r.analysis = report.analysis.clone();
                r.settings = report.settings.clone();
                r.reanalysis = Some(report.clone());
                if !id.is_empty() {
                    let path = this.root.join("audio").join(format!("{id}.json"));
                    let temp = path.with_extension("tmp");
                    fs::write(&temp, serde_json::to_vec_pretty(&r)?)?;
                    fs::rename(temp, path)?;
                }
                {
                    let mut i = this.inner.lock().unwrap();
                    i.automatic_finding = Some(report.finding);
                    i.current = Some(r.clone());
                    i.samples = samples;
                }
                this.add_recording_to_session(&r)?;
                Ok(())
            })();
            let mut i = this.inner.lock().unwrap();
            i.analyzing = false;
            if let Err(e) = result {
                if !this.cancel_analysis.load(Ordering::Relaxed) {
                    i.error = Some(e.to_string());
                }
            }
        });
        Ok(())
    }
    /// Export a directory bundle; caller chooses the parent with a native dialog.
    pub fn export(&self, parent: PathBuf, ids: Vec<String>) -> Result<PathBuf> {
        if ids.len() > 20 {
            bail!("Select at most twenty recordings");
        }
        let saved: Vec<Recording> = load(&self.root.join("audio"))?;
        let chosen = ids
            .iter()
            .map(|id| {
                safe_id(id)?;
                saved
                    .iter()
                    .find(|r| &r.id == id)
                    .cloned()
                    .context("Recording not found")
            })
            .collect::<Result<Vec<_>>>()?;
        let dest = parent.join(format!("esc-diagnostics-{}", id()));
        fs::create_dir(&dest)?;
        for r in &chosen {
            fs::copy(
                self.root.join("audio").join(format!("{}.wav", r.id)),
                dest.join(format!("{}.wav", r.id)),
            )?;
        }
        write_new(dest.join("recordings.json"), &chosen)?;
        write_new(dest.join("sessions.json"), &self.sessions()?)?;
        write_new(dest.join("fingerprints.json"), &self.fingerprints(&saved)?)?;
        let feedback_dir = self.root.join("feedback");
        if feedback_dir.exists() {
            fs::create_dir(dest.join("experiments"))?;
            for entry in fs::read_dir(feedback_dir)? {
                let path = entry?.path();
                if path.extension().is_some_and(|e| e == "json") {
                    fs::copy(
                        &path,
                        dest.join("experiments")
                            .join(path.file_name().context("Experiment filename")?),
                    )?;
                }
            }
        }
        let pwm_root = self.root.join("pwm-tests");
        if pwm_root.exists() {
            fs::create_dir(dest.join("pwm-tests"))?;
            for entry in fs::read_dir(pwm_root)? {
                let path = entry?.path();
                if path.extension().is_some_and(|e| e == "json") {
                    fs::copy(
                        &path,
                        dest.join("pwm-tests")
                            .join(path.file_name().context("PWM report filename")?),
                    )?;
                }
            }
        }
        fs::create_dir(dest.join("measurements"))?;
        for path in fs::read_dir(self.root.join("diagnostics"))? {
            let path = path?.path();
            if path.extension().is_some_and(|e| e == "csv") {
                fs::copy(
                    &path,
                    dest.join("measurements")
                        .join(path.file_name().context("Measurement filename")?),
                )?;
            }
        }
        Ok(dest)
    }
}
#[cfg(not(feature = "microphone"))]
impl Acoustics {
    pub fn microphones() -> Result<Vec<Microphone>> {
        Ok(vec![])
    }
    fn play(&self, _: String) -> Result<()> {
        bail!("Playback is available in the native desktop build")
    }
    fn start(&self, _: String, _: Settings, _: DiagnosticContext) -> Result<()> {
        bail!("Microphone capture is available in the native desktop build")
    }
}
#[cfg(feature = "microphone")]
mod capture {
    use super::*;
    use cpal::{
        traits::{DeviceTrait, HostTrait, StreamTrait},
        SampleFormat,
    };
    use std::{sync::mpsc, thread, time::Duration};
    fn stream<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        tx: mpsc::SyncSender<Vec<f32>>,
        dropped: Arc<AtomicBool>,
        errors: mpsc::SyncSender<cpal::Error>,
    ) -> Result<cpal::Stream>
    where
        T: cpal::SizedSample,
        f32: cpal::FromSample<T>,
    {
        let channels = config.channels as usize;
        let fail = dropped.clone();
        Ok(device.build_input_stream::<T, _, _>(
            config,
            move |data, _| {
                if data.len() > 32768 {
                    dropped.store(true, Ordering::Relaxed);
                    return;
                }
                let converted = data
                    .iter()
                    .map(|v| v.to_sample::<f32>())
                    .collect::<Vec<_>>();
                let mono = esc_audio::mono_input(&converted, channels);
                if tx.try_send(mono).is_err() {
                    dropped.store(true, Ordering::Relaxed);
                }
            },
            move |error| {
                let _ = errors.try_send(error);
                fail.store(true, Ordering::Relaxed);
            },
            Some(Duration::from_secs(3)),
        )?)
    }
    fn output<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        samples: Arc<Vec<f32>>,
        rate: u32,
        done: Arc<AtomicBool>,
    ) -> Result<cpal::Stream>
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        let output_rate = config.sample_rate;
        let channels = config.channels as usize;
        let mut frame = 0;
        let failed = done.clone();
        Ok(device.build_output_stream::<T, _, _>(
            config,
            move |data, _| {
                for output in data.chunks_exact_mut(channels) {
                    let value = esc_audio::playback_sample(&samples, rate, output_rate, frame);
                    if value.is_none() {
                        done.store(true, Ordering::Relaxed);
                    }
                    for channel in output {
                        *channel = cpal::Sample::to_sample::<T>(value.unwrap_or(0.));
                    }
                    frame += 1;
                }
            },
            move |_| failed.store(true, Ordering::Relaxed),
            Some(Duration::from_secs(3)),
        )?)
    }
    impl Acoustics {
        pub(super) fn play(&self, id: String) -> Result<()> {
            let (samples, r) = self.audio_data(&id)?;
            {
                let mut i = self.inner.lock().unwrap();
                if i.playing || i.listening || i.starting {
                    bail!("Stop playback before starting another recording");
                }
                i.playing = true;
            }
            self.playback_stop.store(false, Ordering::Relaxed);
            let this = self.clone();
            thread::spawn(move || {
                let result = (|| -> Result<()> {
                    let host = cpal::default_host();
                    let device = host
                        .default_output_device()
                        .context("No playback output device")?;
                    let supported = device.default_output_config()?;
                    let format = supported.sample_format();
                    let config: cpal::StreamConfig = supported.into();
                    if config.channels == 0 {
                        bail!("Output has no audio channels");
                    }
                    let data = Arc::new(samples);
                    let done = Arc::new(AtomicBool::new(false));
                    let stream = match format {
                        SampleFormat::F32 => output::<f32>(
                            &device,
                            config,
                            data,
                            r.analysis.sample_rate,
                            done.clone(),
                        )?,
                        SampleFormat::I16 => output::<i16>(
                            &device,
                            config,
                            data,
                            r.analysis.sample_rate,
                            done.clone(),
                        )?,
                        SampleFormat::U16 => output::<u16>(
                            &device,
                            config,
                            data,
                            r.analysis.sample_rate,
                            done.clone(),
                        )?,
                        SampleFormat::F64 => output::<f64>(
                            &device,
                            config,
                            data,
                            r.analysis.sample_rate,
                            done.clone(),
                        )?,
                        SampleFormat::I32 => output::<i32>(
                            &device,
                            config,
                            data,
                            r.analysis.sample_rate,
                            done.clone(),
                        )?,
                        _ => bail!("Unsupported playback format {format}"),
                    };
                    if !this.playback_stop.load(Ordering::Relaxed) {
                        stream.play()?;
                    }
                    let begin = std::time::Instant::now();
                    while !done.load(Ordering::Relaxed)
                        && !this.playback_stop.load(Ordering::Relaxed)
                        && begin.elapsed() < Duration::from_secs(62)
                    {
                        thread::sleep(Duration::from_millis(20));
                    }
                    drop(stream);
                    Ok(())
                })();
                let mut i = this.inner.lock().unwrap();
                i.playing = false;
                if let Err(e) = result {
                    i.error = Some(format!("Playback unavailable: {e}"));
                }
            });
            Ok(())
        }
        pub fn microphones() -> Result<Vec<Microphone>> {
            let host = cpal::default_host();
            Ok(host
                .input_devices()?
                .map(|d| Microphone {
                    id: d.id().map(|id| id.to_string()).unwrap_or_default(),
                    name: d.to_string(),
                })
                .filter(|d| !d.id.is_empty())
                .collect())
        }
        pub(super) fn start(
            &self,
            device_id: String,
            settings: Settings,
            context: DiagnosticContext,
        ) -> Result<()> {
            {
                let mut i = self.inner.lock().unwrap();
                if i.listening || i.starting || i.analyzing || i.finalizing || i.playing {
                    bail!("Already listening");
                }
                i.starting = true;
                i.error = None;
                i.current = None;
                i.samples.clear();
            }
            self.stop.store(false, Ordering::Relaxed);
            let this = self.clone();
            let diagnostic_capture = self
                .active
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|s| s.running);
            thread::spawn(move || {
                let result = (|| -> Result<()> {
                    let host = cpal::default_host();
                    let device = if device_id.is_empty() {
                        host.default_input_device()
                    } else {
                        let id = device_id.parse().context("Unknown microphone identifier")?;
                        host.device_by_id(&id)
                    }
                    .context("No microphone is available")?;
                    let supported = device.default_input_config()?;
                    let rate = supported.sample_rate();
                    let format = supported.sample_format();
                    let buffer_size = *supported.buffer_size();
                    let mut config: cpal::StreamConfig = supported.into();
                    if config.channels == 0 || config.channels > 32 {
                        bail!("Microphone reports no input channels");
                    }
                    // Audio observation does not require low-latency callbacks. Request a
                    // bounded 1024-frame buffer when supported rather than inheriting a
                    // tiny system buffer that can overrun while the desktop is busy.
                    if let cpal::SupportedBufferSize::Range { min, max } = buffer_size {
                        let frames = 1024_u32.clamp(min, max);
                        if frames.saturating_mul(u32::from(config.channels)) > 32768 {
                            bail!("Microphone minimum buffer exceeds the bounded capture block");
                        }
                        config.buffer_size = cpal::BufferSize::Fixed(frames);
                    }
                    if this.stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    let input_channels = config.channels;
                    let (tx, rx) = mpsc::sync_channel(8);
                    let (errors, stream_errors) = mpsc::sync_channel(2);
                    let dropped = Arc::new(AtomicBool::new(false));
                    let stream = match format {
                        SampleFormat::F32 => {
                            stream::<f32>(&device, config, tx, dropped.clone(), errors)?
                        }
                        SampleFormat::F64 => {
                            stream::<f64>(&device, config, tx, dropped.clone(), errors)?
                        }
                        SampleFormat::I16 => {
                            stream::<i16>(&device, config, tx, dropped.clone(), errors)?
                        }
                        SampleFormat::I32 => {
                            stream::<i32>(&device, config, tx, dropped.clone(), errors)?
                        }
                        SampleFormat::U16 => {
                            stream::<u16>(&device, config, tx, dropped.clone(), errors)?
                        }
                        _ => bail!("Unsupported microphone sample format: {format}"),
                    };
                    let mut analyzer =
                        Analyzer::new(rate, settings.clone()).map_err(anyhow::Error::msg)?;
                    if this.stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    stream.play()?;
                    {
                        let mut i = this.inner.lock().unwrap();
                        i.current = Some(Self::recording(
                            context,
                            device.to_string(),
                            settings,
                            false,
                        ));
                        if let Some(r) = i.current.as_mut() {
                            r.diagnostic_capture = diagnostic_capture;
                            r.analysis.sample_rate = rate;
                            r.input_channels = input_channels;
                            r.input_format = format.to_string();
                        }
                        i.listening = true;
                        i.starting = false;
                    }
                    let mut samples_count = 0;
                    let capture_started = std::time::Instant::now();
                    let mut published = std::time::Instant::now();
                    while !this.stop.load(Ordering::Relaxed)
                        && samples_count < (rate as usize * 60)
                        && capture_started.elapsed() < Duration::from_secs(60)
                    {
                        if let Ok(error) = stream_errors.try_recv() {
                            bail!("Audio input device reported: {error}");
                        }
                        if dropped.load(Ordering::Relaxed) {
                            bail!("Audio input was interrupted or overloaded; stop and retry. Recording timing is incomplete.");
                        }
                        match rx.recv_timeout(Duration::from_millis(40)) {
                            Ok(samples) => {
                                let samples = &samples
                                    [..samples.len().min(rate as usize * 60 - samples_count)];
                                samples_count += samples.len();
                                analyzer.push(samples);
                                let mut i = this.inner.lock().unwrap();
                                i.samples.extend_from_slice(samples);
                                if published.elapsed() >= Duration::from_millis(100) {
                                    if let Some(r) = i.current.as_mut() {
                                        r.analysis = analyzer.analysis();
                                    }
                                    published = std::time::Instant::now();
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => (),
                            Err(_) => break,
                        }
                    }
                    drop(stream);
                    analyzer.finish();
                    let mut i = this.inner.lock().unwrap();
                    if let Some(r) = i.current.as_mut() {
                        r.analysis = analyzer.analysis();
                    }
                    Ok(())
                })();
                let mut i = this.inner.lock().unwrap();
                i.listening = false;
                i.starting = false;
                if let Err(e) = result {
                    let message=format!("Microphone capture failed: {e}. Check the selected input device and macOS microphone permission before retrying.");
                    i.error = Some(message);
                    if let Some(r) = i.current.as_mut() {
                        r.dropped_audio = true;
                    }
                }
                let save = i
                    .current
                    .as_ref()
                    .filter(|r| r.diagnostic_capture)
                    .cloned()
                    .map(|r| (r, i.samples.clone()));
                i.finalizing = save.is_some();
                drop(i);
                if let Some((r, samples)) = save {
                    let saved = (|| -> Result<()> {
                        let bytes = esc_audio::wav(&samples, r.analysis.sample_rate)
                            .map_err(anyhow::Error::msg)?;
                        fs::write(this.root.join("audio").join(format!("{}.wav", r.id)), bytes)?;
                        write_new(this.root.join("audio").join(format!("{}.json", r.id)), &r)?;
                        this.add_recording_to_session(&r)?;
                        Ok(())
                    })();
                    if let Err(e) = saved {
                        this.inner.lock().unwrap().error =
                            Some(format!("Could not preserve diagnostic recording: {e}"));
                    } else if !this.cancel_analysis.load(Ordering::Relaxed) {
                        let _ = this.reanalyze(r.id, true, Settings::default());
                    }
                }
                this.inner.lock().unwrap().finalizing = false;
            });
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Acoustics, DiagnosticContext, Snapshot) {
        let root =
            std::env::temp_dir().join(format!("acoustic-test-{}-{}", std::process::id(), id()));
        let service = Acoustics::new(root).unwrap();
        let context = DiagnosticContext {
            commanded_pulse: 1000,
            saved_checks: vec![],
            compatible: true,
            peripheral: None,
            working_saved: false,
            device_id: Some("sim-controller".into()),
            identity_scope: "sim-session".into(),
            firmware: "test".into(),
            protocol: 1,
            connected: true,
            simulated: true,
            profile: "WANGCL experimental".into(),
            esc_model: "WANGCL 40A".into(),
            battery: Some(esc_diagnostics::Battery::hrb()),
            config: esc_core::config::Config::default(),
            signal: false,
            firmware_state: "Disarmed".into(),
            physically_verified: false,
            experiment_history: vec![],
        };
        let mut snapshot = Snapshot {
            connected: true,
            simulated: true,
            target: "simulator".into(),
            ..Default::default()
        };
        let mut caps = esc_protocol::Capabilities::new(true, "test", "test");
        caps.device_id = context.device_id.clone();
        snapshot.device = Some(caps);
        let device = esc_protocol::Device::new(snapshot.device.clone().unwrap());
        snapshot.telemetry = Some(esc_protocol::telemetry(&device.esc, 0, true));
        let context = DiagnosticContext {
            firmware: format!("{}:test:test", env!("CARGO_PKG_VERSION")),
            ..context
        };
        (service, context, snapshot)
    }
    #[test]
    fn recordings_comparison_export_delete_and_path_validation() {
        let (audio, context, snapshot) = setup();
        let act = |action| {
            audio
                .act(action, context.clone(), &snapshot, false)
                .unwrap()
        };
        assert!(audio
            .act(
                Action::Start {
                    device: String::new(),
                    settings: Settings::default()
                },
                context.clone(),
                &snapshot,
                false
            )
            .is_err());
        for fixture in ["three", "three-long"] {
            act(Action::Synthetic {
                fixture: fixture.into(),
                settings: Settings::default(),
            });
            act(Action::Mark {
                kind: "esc_power_connected".into(),
                notes: "Synthetic power event, not a physical observation".into(),
            });
            act(Action::Save {
                label: fixture.into(),
                observations: "Synthetic fixture".into(),
            });
        }
        let saved = audio.view(&snapshot).unwrap().saved;
        assert_eq!(saved.len(), 2);
        act(Action::Compare {
            left: saved[0].id.clone(),
            right: saved[1].id.clone(),
        });
        assert!(!audio.view(&snapshot).unwrap().comparison.unwrap().similar);
        let folder = audio
            .export(
                audio.root.clone(),
                saved.iter().map(|r| r.id.clone()).collect(),
            )
            .unwrap();
        assert!(folder.join("recordings.json").exists());
        for r in &saved {
            let bytes = fs::read(folder.join(format!("{}.wav", r.id))).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            assert!(r.simulated);
            assert!(!r.events.is_empty());
        }
        act(Action::Pattern {
            recording: saved[0].id.clone(),
            name: "Three tones".into(),
            manufacturer: "WANGCL".into(),
            model: "WANGCL 40A".into(),
            meaning: "Unknown".into(),
            source: "Synthetic test".into(),
            verification: "experimental".into(),
        });
        let patterns = audio.view(&snapshot).unwrap().patterns;
        assert_eq!(patterns.len(), 1);
        let mut pattern = patterns[0].clone();
        assert!(pattern
            .interpretation("WANGCL", "WANGCL 40A", &saved[0].analysis)
            .contains("unconfirmed"));
        pattern.verification = "documented".into();
        pattern.source = "Applicable model instructions".into();
        assert!(pattern
            .interpretation("WANGCL", "WANGCL 40A", &saved[0].analysis)
            .contains("Recorded interpretation"));
        assert!(pattern
            .interpretation("Other", "Other model", &saved[0].analysis)
            .contains("unconfirmed"));

        assert!(audio
            .act(
                Action::Pattern {
                    recording: saved[0].id.clone(),
                    name: "Fake confirmed meaning".into(),
                    manufacturer: "WANGCL".into(),
                    model: "WANGCL 40A".into(),
                    meaning: "Armed".into(),
                    source: "Synthetic test".into(),
                    verification: "verified".into()
                },
                context.clone(),
                &snapshot,
                false
            )
            .is_err());
        assert!(audio
            .act(
                Action::Delete {
                    id: "../unsafe".into()
                },
                context.clone(),
                &snapshot,
                false
            )
            .is_err());
        act(Action::Delete {
            id: saved[0].id.clone(),
        });
        assert_eq!(audio.view(&snapshot).unwrap().saved.len(), 1);
        fs::remove_dir_all(&audio.root).unwrap();
    }
    #[test]
    fn event_correlation_keeps_distinct_messages_at_the_same_monotonic_time() {
        let (audio, context, mut snapshot) = setup();
        audio
            .act(
                Action::Synthetic {
                    fixture: "three".into(),
                    settings: Settings::default(),
                },
                context,
                &snapshot,
                false,
            )
            .unwrap();
        let time = monotonic_ms();
        for message in ["Configuration acknowledged", "STOP requested"] {
            snapshot.history.push(crate::device::Log {
                monotonic_ms: time,
                timestamp_ms: timestamp(),
                category: "diagnostic".into(),
                level: "info".into(),
                message: message.into(),
                response: None,
            });
        }
        for _ in 0..2 {
            let view = audio.view(&snapshot).unwrap();
            let events = view.current.unwrap().events;
            assert_eq!(events.iter().filter(|e| e.kind == "diagnostic").count(), 2);
        }
        fs::remove_dir_all(&audio.root).unwrap();
    }
    #[test]
    fn smart_memory_resumes_and_scopes_evidence_without_motor_commands() {
        let (audio, context, snapshot) = setup();
        audio
            .act(
                Action::SmartStart {
                    behaviour: "twitching".into(),
                    notes: "Observed only in simulation".into(),
                },
                context.clone(),
                &snapshot,
                false,
            )
            .unwrap();
        let current = audio.view(&snapshot).unwrap().active_session.unwrap();
        assert_eq!(current.report.proposals[0].id, "phases");
        audio
            .act(
                Action::SmartResult {
                    investigation: "phases".into(),
                    outcome: "supports".into(),
                    notes: "Synthetic phase discontinuity".into(),
                    source: "Fixture".into(),
                },
                context.clone(),
                &snapshot,
                false,
            )
            .unwrap();
        let restored = Acoustics::new(audio.root.clone()).unwrap();
        restored
            .act(
                Action::SmartResume {
                    id: current.id.clone(),
                },
                context.clone(),
                &snapshot,
                false,
            )
            .unwrap();
        assert!(!restored
            .view(&snapshot)
            .unwrap()
            .active_session
            .unwrap()
            .report
            .proposals
            .iter()
            .any(|p| p.id == "phases"));
        let physical = DiagnosticContext {
            simulated: false,
            device_id: Some("physical-other".into()),
            ..context
        };
        restored
            .act(
                Action::SmartResume { id: current.id },
                physical.clone(),
                &snapshot,
                false,
            )
            .unwrap();
        let changed = restored.view(&snapshot).unwrap().active_session.unwrap();
        assert!(changed.report.proposals.iter().any(|p| p.id == "phases"));
        assert!(changed.observations.is_empty());
        assert!(!changed.archived_observations.is_empty());
        assert!(restored
            .act(
                Action::SmartSimulation {
                    scenario: esc_diagnostics::Scenario::MissingPhase
                },
                physical,
                &snapshot,
                false
            )
            .is_err());
        fs::remove_dir_all(&audio.root).unwrap();
    }
    #[test]
    fn independent_import_timeline_and_fingerprint_survive_restart_without_devices() {
        let (audio, context, snapshot) = setup();
        let act = |action| audio.act(action, context.clone(), &snapshot, false);
        act(Action::SmartStart {
            behaviour: "nothing".into(),
            notes: String::new(),
        })
        .unwrap();
        act(Action::ImportMeasurements {text:"offset_ms,quantity,value,unit,source\n0,pwm_frequency,50,Hz,scope\n0,pwm_pulse,1000,us,scope".into(),source:"scope.csv".into()}).unwrap();
        act(Action::Mark {
            kind: "esc_power_connected".into(),
            notes: "Operator connected battery after scope capture".into(),
        })
        .unwrap();
        let session = audio.view(&snapshot).unwrap().active_session.unwrap();
        assert!(session
            .report
            .milestones
            .iter()
            .any(|m| m.id == "signal" && m.complete));
        assert!(session
            .report
            .milestones
            .iter()
            .filter(|m| ["arming", "rotation"].contains(&m.id.as_str()))
            .all(|m| !m.complete));
        assert!(session
            .timeline
            .iter()
            .any(|e| e.kind == "instrument_import"));
        assert!(session
            .timeline
            .iter()
            .any(|e| e.kind == "esc_power_connected"));
        act(Action::Synthetic {
            fixture: "three".into(),
            settings: Settings::default(),
        })
        .unwrap();
        act(Action::Save {
            label: "Unknown synthetic pattern".into(),
            observations: String::new(),
        })
        .unwrap();
        let first = audio.view(&snapshot).unwrap().fingerprints;
        assert_eq!(first.len(), 1);
        assert!(first[0].simulated);
        assert!(first[0].meaning.contains("Unknown"));
        let restored = Acoustics::new(audio.root.clone()).unwrap();
        assert_eq!(
            restored.view(&snapshot).unwrap().fingerprints[0].id,
            first[0].id
        );
        assert!(act(Action::Play { id: String::new() }).is_err());
        assert!(act(Action::ImportMeasurements {
            text: "invalid".into(),
            source: "capture.csv".into()
        })
        .is_err());
        fs::remove_dir_all(&audio.root).unwrap();
    }
    #[test]
    fn imported_labelled_reference_is_not_physical_esc_evidence() {
        let (audio, context, snapshot) = setup();
        let samples = esc_audio::fixture("three", 48000);
        let bytes = esc_audio::wav(&samples, 48000).unwrap();
        let id = audio
            .import_reference(
                &bytes,
                "Known motor reference supplied by operator".into(),
                context.clone(),
            )
            .unwrap();
        audio
            .act(
                Action::AcousticLabel {
                    id: id.clone(),
                    category: "smooth_rotation".into(),
                },
                context.clone(),
                &snapshot,
                false,
            )
            .unwrap();
        audio
            .act(
                Action::SmartStart {
                    behaviour: "nothing".into(),
                    notes: String::new(),
                },
                context,
                &snapshot,
                false,
            )
            .unwrap();
        let view = audio.view(&snapshot).unwrap();
        let reference = view.saved.iter().find(|r| r.id == id).unwrap();
        assert!(reference.reference);
        assert_eq!(reference.acoustic_label.as_deref(), Some("smooth_rotation"));
        assert!(view
            .active_session
            .unwrap()
            .observations
            .iter()
            .all(|o| !matches!(o,Observation::Acoustic {recording,..} if recording==&id)));
        assert!(view.fingerprints.iter().all(|f| f.reference));
        assert!(reference.analysis.behaviour.is_some());
        fs::remove_dir_all(&audio.root).unwrap();
    }
}
