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
#[derive(Clone, Serialize)]
pub struct AudioView {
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
    root: PathBuf,
    inner: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<Session>>>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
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
fn write_new<T: Serialize>(p: PathBuf, data: &T) -> Result<()> {
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)?;
    f.write_all(&serde_json::to_vec_pretty(data)?)?;
    f.sync_all()?;
    Ok(())
}
fn id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!("{}-{}", timestamp(), NEXT.fetch_add(1, Ordering::Relaxed))
}
impl Acoustics {
    pub fn new(root: PathBuf) -> Result<Self> {
        for dir in ["audio", "patterns", "diagnostics"] {
            fs::create_dir_all(root.join(dir))?;
        }
        Ok(Self {
            root,
            inner: Default::default(),
            stop: Arc::new(AtomicBool::new(true)),
            active: Default::default(),
        })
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
    pub fn view(&self, s: &Snapshot) -> Result<AudioView> {
        self.observe(s);
        let patterns: Vec<Pattern> = load(&self.root.join("patterns"))?;
        // Library reads and pattern matching must not hold the capture worker's lock.
        let (listening, starting, error, current, comparison) = {
            let inner = self.inner.lock().unwrap();
            (
                inner.listening,
                inner.starting,
                inner.error.clone(),
                inner.current.clone(),
                inner.comparison.clone(),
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
        Ok(AudioView {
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
            Action::Stop => self.stop(),
            Action::Clear => {
                let mut i = self.inner.lock().unwrap();
                if i.listening || i.starting {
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
                if i.listening || i.starting {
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
                if i.listening || i.starting {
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
            Action::SmartStart { behaviour, notes } => {
                if notes.len() > 4000 || behaviour.len() > 120 {
                    bail!("Keep observations concise");
                }
                let mut observations = vec![Observation::Operator { behaviour, notes }];
                let saved: Vec<Recording> = load(&self.root.join("audio"))?;
                for r in saved.iter().filter(|r| {
                    r.context.scope() == context.scope() && r.simulated == context.simulated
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
                if session.context.scope() != context.scope() {
                    session.history.push(session.context.clone());
                    session
                        .archived_observations
                        .append(&mut session.observations);
                }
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
                session.observations.push(Self::acoustic_observation(r));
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
    /// Export a directory bundle; caller chooses the parent with a native dialog.
    pub fn export(&self, parent: PathBuf, ids: Vec<String>) -> Result<PathBuf> {
        if ids.is_empty() || ids.len() > 20 {
            bail!("Select one to twenty recordings");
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
        Ok(dest)
    }
}
#[cfg(not(feature = "microphone"))]
impl Acoustics {
    pub fn microphones() -> Result<Vec<Microphone>> {
        Ok(vec![])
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
                if data.len() / channels > 32768 {
                    dropped.store(true, Ordering::Relaxed);
                    return;
                }
                let mono = data
                    .chunks_exact(channels)
                    .map(|frame| {
                        frame.iter().map(|v| v.to_sample::<f32>()).sum::<f32>() / channels as f32
                    })
                    .collect::<Vec<_>>();
                if tx.try_send(mono).is_err() {
                    dropped.store(true, Ordering::Relaxed);
                }
            },
            move |_| {
                fail.store(true, Ordering::Relaxed);
            },
            Some(Duration::from_secs(3)),
        )?)
    }
    impl Acoustics {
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
                if i.listening || i.starting {
                    bail!("Already listening");
                }
                i.starting = true;
                i.error = None;
                i.current = None;
                i.samples.clear();
            }
            self.stop.store(false, Ordering::Relaxed);
            let this = self.clone();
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
                    let config: cpal::StreamConfig = supported.into();
                    if config.channels == 0 {
                        bail!("Microphone reports no input channels");
                    }
                    if this.stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    let (tx, rx) = mpsc::sync_channel(8);
                    let dropped = Arc::new(AtomicBool::new(false));
                    let stream = match format {
                        SampleFormat::F32 => stream::<f32>(&device, config, tx, dropped.clone())?,
                        SampleFormat::F64 => stream::<f64>(&device, config, tx, dropped.clone())?,
                        SampleFormat::I16 => stream::<i16>(&device, config, tx, dropped.clone())?,
                        SampleFormat::I32 => stream::<i32>(&device, config, tx, dropped.clone())?,
                        SampleFormat::U16 => stream::<u16>(&device, config, tx, dropped.clone())?,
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
                        i.listening = true;
                        i.starting = false;
                    }
                    let mut samples_count = 0;
                    let capture_started = std::time::Instant::now();
                    while !this.stop.load(Ordering::Relaxed)
                        && samples_count < (rate as usize * 60)
                        && capture_started.elapsed() < Duration::from_secs(60)
                    {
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
                                if let Some(r) = i.current.as_mut() {
                                    r.analysis = analyzer.analysis();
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
                    let message=format!("Microphone unavailable or access denied: {e}. Check macOS System Settings → Privacy & Security → Microphone, allow this app, then choose Start listening again.");
                    i.error = Some(message);
                    if let Some(r) = i.current.as_mut() {
                        r.dropped_audio = true;
                    }
                }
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
        (service, context, Snapshot::default())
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
}
