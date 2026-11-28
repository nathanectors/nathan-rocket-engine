use crate::{
    experiments::{Experiment, Observation, Progress, RunRecord, Step},
    store::{timestamp, Store},
    tooling,
};
use anyhow::{anyhow, bail, Result};
use esc_core::{serial::LineDecoder, State};
use esc_protocol::{
    Capabilities, Command, Device, Operation, Request, Response, Telemetry, VERSION,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Serialize)]
pub struct Port {
    pub name: String,
    pub label: String,
    pub likely_esp32: bool,
}
pub fn ports() -> Result<Vec<Port>> {
    Ok(serialport::available_ports()?
        .into_iter()
        .map(|p| {
            let (label, likely) = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => {
                    let likely = [0x10c4, 0x1a86, 0x0403, 0x303a].contains(&u.vid);
                    (
                        format!(
                            "{} · {:04x}:{:04x}",
                            u.product.unwrap_or_else(|| "USB UART".into()),
                            u.vid,
                            u.pid
                        ),
                        likely,
                    )
                }
                _ => ("Serial device".into(), false),
            };
            Port {
                name: p.port_name,
                label,
                likely_esp32: likely,
            }
        })
        .collect())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Log {
    #[serde(default)]
    pub monotonic_ms: u64,
    pub timestamp_ms: u64,
    pub category: String,
    pub level: String,
    pub message: String,
    pub response: Option<Response>,
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct Snapshot {
    pub connection_id: u64,
    pub connected: bool,
    pub connecting: bool,
    pub target: String,
    pub simulated: bool,
    pub device: Option<Capabilities>,
    pub telemetry: Option<Telemetry>,
    pub history: Vec<Log>,
    pub last_ack: Option<u64>,
    pub last_command: Option<String>,
    pub error: Option<String>,
    pub heartbeat: bool,
    pub experiment: Progress,
}
fn log(
    s: &Arc<Mutex<Snapshot>>,
    category: &str,
    level: &str,
    message: String,
    response: Option<Response>,
) {
    let mut s = s.lock().unwrap();
    s.history.push(Log {
        monotonic_ms: crate::store::monotonic_ms(),
        timestamp_ms: timestamp(),
        category: category.into(),
        level: level.into(),
        message,
        response,
    });
    if s.history.len() > 400 {
        s.history.remove(0);
    }
}
fn update(s: &Arc<Mutex<Snapshot>>, r: Response) {
    let mut state = s.lock().unwrap();
    state.telemetry = Some(r.telemetry.clone());
    if let Some(d) = &r.device {
        state.device = Some(d.clone());
    }
    if r.id.is_some() && r.ok {
        state.last_ack = r.id;
        if let Some(request) = state
            .history
            .iter()
            .rev()
            .filter(|l| l.category == "command")
            .filter_map(|l| serde_json::from_str::<Request>(&l.message).ok())
            .find(|q| Some(q.id) == r.id)
        {
            if !matches!(request.command, Operation::Esc(Command::Heartbeat)) {
                state.last_command = serde_json::to_string(&request.command).ok();
            }
        }
    }
    if !r.ok {
        state.error = Some(r.message.clone());
    }
    drop(state);
    log(
        s,
        if r.id.is_some() {
            "response"
        } else {
            "telemetry"
        },
        if r.ok { "info" } else { "error" },
        r.message.clone(),
        Some(r),
    );
}
pub fn needs_consent(op: &Operation) -> bool {
    matches!(
        op,
        Operation::Configure {
            confirm_extended_range: true,
            ..
        } | Operation::Esc(
            Command::Arm
                | Command::ConfirmArmed
                | Command::Pwm(_)
                | Command::Ramp(..)
                | Command::Calibrate
                | Command::ConfirmCalibration
                | Command::ConfirmRange
                | Command::Signal(true)
        )
    )
}
enum Action {
    Operation(Operation),
    Start(Experiment),
    Resume { actual: String, beeps: String },
    Outcome(String),
    Heartbeat(bool),
}
#[derive(Clone)]
pub struct Connection {
    tx: mpsc::SyncSender<Action>,
    pub snapshot: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    close: Arc<AtomicBool>,
    lease: Arc<Mutex<Instant>>,
    done: Arc<AtomicBool>,
}
impl Connection {
    pub fn connect(target: &str, authorized: bool, store: Store) -> Result<Self> {
        if !target.starts_with("simulator") {
            if !authorized {
                bail!("Opening serial may reset a board: confirm physical safety first");
            }
            tooling::validate_port(target)?;
        }
        let transport = if target.starts_with("simulator") {
            Transport::Sim {
                device: Box::new(Device::new(Capabilities::new(
                    true,
                    "simulated",
                    "simulated",
                ))),
                responses: VecDeque::new(),
                mismatch: target == "simulator-mismatch",
                errors: target == "simulator-errors",
            }
        } else {
            Transport::Real {
                port: serialport::new(target, 115200)
                    .timeout(Duration::from_millis(10))
                    .open()?,
                decoder: LineDecoder::with_limit(4096),
            }
        };
        let (tx, rx) = mpsc::sync_channel(32);
        static NEXT_CONNECTION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let snapshot = Arc::new(Mutex::new(Snapshot {
            connection_id: NEXT_CONNECTION.fetch_add(1, Ordering::SeqCst),
            target: target.into(),
            simulated: target.starts_with("simulator"),
            connecting: true,
            heartbeat: true,
            ..Default::default()
        }));
        let c = Self {
            tx,
            snapshot,
            stop: Arc::new(AtomicBool::new(false)),
            close: Arc::new(AtomicBool::new(false)),
            lease: Arc::new(Mutex::new(Instant::now())),
            done: Arc::new(AtomicBool::new(false)),
        };
        let worker = c.clone();
        thread::spawn(move || {
            if let Err(e) = work(&worker, rx, transport, &store) {
                log(&worker.snapshot, "connection", "error", e.to_string(), None);
                worker.snapshot.lock().unwrap().error = Some(e.to_string());
            }
            let mut s = worker.snapshot.lock().unwrap();
            s.connected = false;
            s.connecting = false;
            drop(s);
            worker.done.store(true, Ordering::SeqCst);
        });
        Ok(c)
    }
    pub fn operation(&self, op: Operation, authorized: bool) -> Result<()> {
        if needs_consent(&op) && !authorized {
            bail!("Explicit operator confirmation required");
        }
        if matches!(op, Operation::Esc(Command::Stop)) {
            self.emergency_stop();
            return Ok(());
        }
        self.send(Action::Operation(op))
    }
    fn send(&self, a: Action) -> Result<()> {
        if self.done.load(Ordering::SeqCst) {
            bail!("Device disconnected");
        }
        self.tx
            .try_send(a)
            .map_err(|e| anyhow!("Command queue unavailable: {e}"))
    }
    pub fn emergency_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
    pub fn disconnect(&self) {
        self.close.store(true, Ordering::SeqCst);
    }
    pub fn wait_closed(&self) -> Result<()> {
        let start = Instant::now();
        while !self.done.load(Ordering::SeqCst) {
            if start.elapsed() > Duration::from_secs(3) {
                bail!("Serial worker has not released port");
            }
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
    pub fn view(&self) -> Snapshot {
        *self.lease.lock().unwrap() = Instant::now();
        self.snapshot.lock().unwrap().clone()
    }
    pub fn heartbeat(&self, enabled: bool) -> Result<()> {
        self.send(Action::Heartbeat(enabled))
    }
    pub fn start(&self, e: Experiment, authorized: bool) -> Result<()> {
        if !authorized {
            bail!("Preview and explicitly authorize experiment before execution");
        }
        e.validate()?;
        self.send(Action::Start(e))
    }
    pub fn resume(&self, actual: String, beeps: String, authorized: bool) -> Result<()> {
        let progress = self.snapshot.lock().unwrap().experiment.clone();
        if (progress.confirm_armed || progress.calibration) && !authorized {
            bail!("Separate explicit arming/calibration confirmation required");
        }
        if actual.len() > 4000 || beeps.len() > 2000 {
            bail!("Observation too long");
        }
        self.send(Action::Resume { actual, beeps })
    }
    pub fn outcome(&self, outcome: String) -> Result<()> {
        if !["pass", "fail", "inconclusive"].contains(&outcome.as_str()) {
            bail!("Unknown outcome");
        }
        self.send(Action::Outcome(outcome))
    }
}
enum Transport {
    Sim {
        device: Box<Device>,
        responses: VecDeque<Response>,
        mismatch: bool,
        errors: bool,
    },
    Real {
        port: Box<dyn serialport::SerialPort>,
        decoder: LineDecoder,
    },
}
impl Transport {
    fn send(&mut self, r: &Request, now: u64) -> Result<()> {
        let wire = esc_protocol::encode(r)?;
        match self {
            Self::Sim {
                device,
                responses,
                mismatch,
                errors,
            } => {
                let mut response = device.line(&wire, now);
                if *mismatch {
                    response.version = 99;
                }
                if *errors
                    && matches!(
                        r.command,
                        Operation::Esc(Command::Pwm(_) | Command::Ramp(..))
                    )
                {
                    response.ok = false;
                    response.error = Some(esc_protocol::ErrorCode::InvalidCommand);
                    response.message = "Injected simulator command error".into();
                    device.esc.communications_lost();
                    response.telemetry = esc_protocol::telemetry(&device.esc, now, true);
                }
                responses.push_back(response);
                Ok(())
            }
            Self::Real { port, .. } => {
                port.write_all(wire.as_bytes())?;
                Ok(())
            }
        }
    }
    fn poll(
        &mut self,
        now: u64,
        periodic: bool,
        mut raw: impl FnMut(String),
    ) -> Result<Vec<Response>> {
        match self {
            Self::Sim {
                device, responses, ..
            } => {
                device.esc.tick(now);
                let mut r: Vec<_> = responses.drain(..).collect();
                if periodic {
                    r.push(device.tick(now));
                }
                Ok(r)
            }
            Self::Real { port, decoder } => {
                let mut bytes = [0u8; 512];
                let mut out = vec![];
                match port.read(&mut bytes) {
                    Ok(n) => {
                        for byte in &bytes[..n] {
                            if let Some(line) = decoder.push(*byte) {
                                match line {
                                    Ok(line) => match serde_json::from_str::<Response>(&line) {
                                        Ok(response) => out.push(response),
                                        Err(_) => raw(line),
                                    },
                                    Err(e) => raw(format!("Discarded serial frame: {e}")),
                                }
                            }
                        }
                    }
                    Err(e)
                        if [std::io::ErrorKind::TimedOut, std::io::ErrorKind::WouldBlock]
                            .contains(&e.kind()) => {}
                    Err(e) => return Err(e.into()),
                }
                Ok(out)
            }
        }
    }
}
struct Runner {
    index: usize,
    wake: u64,
    waiting: bool,
    pending: Option<u64>,
    record: RunRecord,
}
fn progress(
    s: &Arc<Mutex<Snapshot>>,
    r: &Runner,
    waiting: Option<String>,
    armed: bool,
    calibration: bool,
) {
    s.lock().unwrap().experiment = Progress {
        active: true,
        index: r.index,
        waiting,
        confirm_armed: armed,
        calibration,
        record: Some(r.record.clone()),
    };
}
fn finish(c: &Connection, runner: &mut Option<Runner>, store: &Store, outcome: &str) -> Result<()> {
    if let Some(mut r) = runner.take() {
        r.record.finished_ms = Some(timestamp());
        r.record.outcome = outcome.into();
        store.save_result(&r.record)?;
        let mut s = c.snapshot.lock().unwrap();
        s.experiment.active = false;
        s.experiment.waiting = None;
        s.experiment.record = Some(r.record);
        drop(s);
        log(
            &c.snapshot,
            "experiment",
            "info",
            format!("Experiment {outcome}"),
            None,
        );
    }
    Ok(())
}
fn send(
    t: &mut Transport,
    c: &Connection,
    pending: &mut HashMap<u64, Instant>,
    id: &mut u64,
    op: Operation,
    now: u64,
) -> Result<u64> {
    *id += 1;
    let request = Request {
        version: VERSION,
        id: *id,
        command: op,
    };
    log(
        &c.snapshot,
        "command",
        "info",
        serde_json::to_string(&request)?,
        None,
    );
    t.send(&request, now)?;
    pending.insert(*id, Instant::now());
    Ok(*id)
}
fn work(c: &Connection, rx: mpsc::Receiver<Action>, mut t: Transport, store: &Store) -> Result<()> {
    let result = work_inner(c, rx, &mut t, store);
    if result.is_err() {
        let request = Request {
            version: VERSION,
            id: u64::MAX,
            command: Operation::Esc(Command::Stop),
        };
        let _ = t.send(&request, 0);
    }
    result
}
fn work_inner(
    c: &Connection,
    rx: mpsc::Receiver<Action>,
    t: &mut Transport,
    store: &Store,
) -> Result<()> {
    let clock = Instant::now();
    let mut id = 0;
    let mut pending = HashMap::new();
    let mut runner: Option<Runner> = None;
    let mut heartbeat = true;
    let mut last_heartbeat = 0;
    let mut last_telemetry = 0;
    let mut last_seen = Instant::now();
    let mut handshake = send(t, c, &mut pending, &mut id, Operation::Handshake, 0)?;
    let mut handshake_sent = 0;
    loop {
        let now = clock.elapsed().as_millis() as u64;
        if c.stop.swap(false, Ordering::SeqCst) {
            while rx.try_recv().is_ok() {}
            send(
                t,
                c,
                &mut pending,
                &mut id,
                Operation::Esc(Command::Stop),
                now,
            )?;
            finish(c, &mut runner, store, "cancelled")?;
        }
        if c.close.load(Ordering::SeqCst) {
            let _ = send(
                t,
                c,
                &mut pending,
                &mut id,
                Operation::Esc(Command::Stop),
                now,
            );
            finish(c, &mut runner, store, "disconnected")?;
            return Ok(());
        }
        let periodic = now.saturating_sub(last_telemetry) >= 200;
        if periodic {
            last_telemetry = now;
        }
        for response in t.poll(now, periodic, |line| {
            log(&c.snapshot, "serial", "info", line, None)
        })? {
            if response.version != VERSION
                || response
                    .device
                    .as_ref()
                    .is_some_and(|d| d.protocol_version != VERSION)
            {
                bail!("Protocol mismatch: expected {VERSION}; connection closed without arming");
            }
            last_seen = Instant::now();
            if let Some(ack) = response.id {
                pending.remove(&ack);
                if ack == handshake {
                    if !response.ok {
                        bail!("Handshake rejected: {}", response.message);
                    }
                    let mut s = c.snapshot.lock().unwrap();
                    s.connected = true;
                    s.connecting = false;
                }
                if runner.as_ref().is_some_and(|r| r.pending == Some(ack)) {
                    if !response.ok {
                        send(
                            t,
                            c,
                            &mut pending,
                            &mut id,
                            Operation::Esc(Command::Stop),
                            now,
                        )?;
                        finish(c, &mut runner, store, "failed")?;
                    } else if let Some(r) = runner.as_mut() {
                        r.pending = None;
                    }
                }
            }
            update(&c.snapshot, response);
        }
        if pending
            .values()
            .any(|sent| sent.elapsed() > Duration::from_secs(3))
            || last_seen.elapsed() > Duration::from_secs(3)
        {
            let _ = send(
                t,
                c,
                &mut pending,
                &mut id,
                Operation::Esc(Command::Stop),
                now,
            );
            finish(c, &mut runner, store, "communications-lost")?;
            bail!("Serial acknowledgement/telemetry timeout; device watchdog must stop output");
        }
        let connected = c.snapshot.lock().unwrap().connected;
        if !connected {
            if now.saturating_sub(handshake_sent) >= 500 {
                pending.remove(&handshake);
                handshake = send(t, c, &mut pending, &mut id, Operation::Handshake, now)?;
                handshake_sent = now;
            }
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        if heartbeat
            && c.lease.lock().unwrap().elapsed() < Duration::from_millis(1500)
            && now.saturating_sub(last_heartbeat) >= 250
        {
            send(
                t,
                c,
                &mut pending,
                &mut id,
                Operation::Esc(Command::Heartbeat),
                now,
            )?;
            last_heartbeat = now;
        }
        if let Ok(action) = rx.try_recv() {
            match action {
                Action::Heartbeat(enabled) => {
                    heartbeat = enabled;
                    c.snapshot.lock().unwrap().heartbeat = enabled;
                }
                Action::Operation(op) => {
                    if runner.is_some()
                        && !matches!(op, Operation::Esc(Command::Status | Command::Heartbeat))
                    {
                        log(
                            &c.snapshot,
                            "command",
                            "error",
                            "Cancel active experiment before manual control".into(),
                            None,
                        );
                    } else {
                        send(t, c, &mut pending, &mut id, op, now)?;
                    }
                }
                Action::Start(definition) => {
                    if runner.is_some() {
                        log(
                            &c.snapshot,
                            "experiment",
                            "error",
                            "Experiment already active".into(),
                            None,
                        );
                    } else if c
                        .snapshot
                        .lock()
                        .unwrap()
                        .telemetry
                        .as_ref()
                        .is_none_or(|t| t.state != State::Disarmed)
                    {
                        log(
                            &c.snapshot,
                            "experiment",
                            "error",
                            "DISARM before starting experiment".into(),
                            None,
                        );
                    } else {
                        let r = Runner {
                            index: 0,
                            wake: 0,
                            waiting: false,
                            pending: None,
                            record: RunRecord {
                                id: format!("run-{}", timestamp()),
                                started_ms: timestamp(),
                                finished_ms: None,
                                simulated: c.snapshot.lock().unwrap().simulated,
                                definition,
                                outcome: "inconclusive".into(),
                                observations: vec![],
                            },
                        };
                        progress(&c.snapshot, &r, None, false, false);
                        runner = Some(r);
                    }
                }
                Action::Resume { actual, beeps } => {
                    if let Some(r) = runner.as_mut() {
                        if r.waiting {
                            let p = c.snapshot.lock().unwrap().experiment.clone();
                            r.record.observations.push(Observation {
                                timestamp_ms: timestamp(),
                                step: r.index.saturating_sub(1),
                                actual,
                                beeps,
                            });
                            r.waiting = false;
                            let op = if p.calibration {
                                Some(Command::ConfirmCalibration)
                            } else if p.confirm_armed {
                                Some(Command::ConfirmArmed)
                            } else {
                                None
                            };
                            if let Some(op) = op {
                                r.pending = Some(send(
                                    t,
                                    c,
                                    &mut pending,
                                    &mut id,
                                    Operation::Esc(op),
                                    now,
                                )?);
                            }
                            progress(&c.snapshot, r, None, false, false);
                        }
                    }
                }
                Action::Outcome(outcome) => {
                    if runner.is_none() {
                        let mut s = c.snapshot.lock().unwrap();
                        if let Some(record) = s.experiment.record.as_mut() {
                            record.outcome = outcome;
                            store.save_result(record)?;
                        }
                    }
                }
            }
        }
        if let Some(r) = runner.as_mut() {
            if r.pending.is_none() && !r.waiting && now >= r.wake {
                if r.index >= r.record.definition.steps.len() {
                    finish(c, &mut runner, store, "inconclusive")?;
                } else {
                    let step = r.record.definition.steps[r.index].clone();
                    r.index += 1;
                    let mut op = None;
                    match step {
                        Step::Configure { config } => {
                            op = Some(Operation::Configure {
                                config,
                                confirm_extended_range: false,
                            })
                        }
                        Step::EnablePwm => op = Some(Operation::Esc(Command::Arm)),
                        Step::DisablePwm => op = Some(Operation::Esc(Command::Signal(false))),
                        Step::SetPulse { us } => op = Some(Operation::Esc(Command::Pwm(us))),
                        Step::Ramp {
                            target_us,
                            duration_ms,
                        } => op = Some(Operation::Esc(Command::Ramp(target_us, duration_ms))),
                        Step::Stop => {
                            op = Some(Operation::Esc(Command::Stop));
                            // STOP is terminal even if a definition contains later steps.
                            r.index = r.record.definition.steps.len();
                        }
                        Step::Disarm => op = Some(Operation::Esc(Command::Disarm)),
                        Step::Wait { ms } => r.wake = now + ms,
                        Step::Confirm {
                            prompt,
                            confirm_armed,
                        } => {
                            r.waiting = true;
                            progress(&c.snapshot, r, Some(prompt), confirm_armed, false);
                        }
                        Step::Observe { prompt } => {
                            r.waiting = true;
                            progress(&c.snapshot, r, Some(prompt), false, false);
                        }
                        Step::Calibrate => {
                            op = Some(Operation::Esc(Command::Calibrate));
                            r.waiting = true;
                            progress(&c.snapshot,r,Some("Separately authorize calibration: MAX 3s, MIN 3s; possible full-speed motion. Confirm only with safe mechanics and independently verified protocol; send within firmware confirmation window.".into()),false,true);
                        }
                    }
                    if let Some(op) = op {
                        r.pending = Some(send(t, c, &mut pending, &mut id, op, now)?);
                    }
                    if !r.waiting {
                        progress(&c.snapshot, r, None, false, false);
                    }
                }
            }
            if runner
                .as_ref()
                .is_some_and(|r| timestamp().saturating_sub(r.record.started_ms) > 900000)
            {
                send(
                    t,
                    c,
                    &mut pending,
                    &mut id,
                    Operation::Esc(Command::Stop),
                    now,
                )?;
                finish(c, &mut runner, store, "timeout")?;
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> Store {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Store::new(std::env::temp_dir().join(format!(
            "lab-device-{}-{}-{}",
            std::process::id(),
            timestamp(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        )))
        .unwrap()
    }
    fn wait(c: &Connection, p: impl Fn(&Snapshot) -> bool) {
        let start = Instant::now();
        loop {
            if p(&c.view()) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{:?}", c.view());
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn simulator_handshake_errors_disconnect_reconnect() {
        let store = store();
        let c = Connection::connect("simulator", false, store.clone()).unwrap();
        wait(&c, |s| s.connected);
        assert!(c.view().device.unwrap().simulated);
        assert!(c
            .operation(Operation::Esc(Command::Pwm(1050)), false)
            .is_err());
        c.operation(Operation::Esc(Command::Pwm(1050)), true)
            .unwrap();
        wait(&c, |s| s.error.is_some());
        c.disconnect();
        c.wait_closed().unwrap();
        let next = Connection::connect("simulator", false, store).unwrap();
        wait(&next, |s| s.connected);
        assert_eq!(next.view().telemetry.unwrap().state, State::Disarmed);
        next.disconnect();
        next.wait_closed().unwrap();
    }
    #[test]
    fn protocol_mismatch_and_missing_port() {
        let c = Connection::connect("simulator-mismatch", false, store()).unwrap();
        wait(&c, |s| s.error.is_some());
        assert!(!c.view().connected);
        assert!(Connection::connect("/dev/cu.definitely-missing-nathan", true, store()).is_err());
    }
    #[test]
    fn experiment_cancel_is_priority_stop() {
        let c = Connection::connect("simulator", false, store()).unwrap();
        wait(&c, |s| s.connected);
        let mut e = crate::experiments::templates().remove(0);
        e.steps = vec![Step::Wait { ms: 60000 }];
        c.start(e, true).unwrap();
        wait(&c, |s| s.experiment.active);
        c.emergency_stop();
        wait(&c, |s| {
            !s.experiment.active
                && s.telemetry
                    .as_ref()
                    .is_some_and(|t| t.state == State::EmergencyStop)
        });
        assert_eq!(c.view().experiment.record.unwrap().outcome, "cancelled");
        c.disconnect();
        c.wait_closed().unwrap();
    }
    #[test]
    fn simulated_watchdog_and_ramp_stop_independent_of_ui() {
        let c = Connection::connect("simulator", false, store()).unwrap();
        wait(&c, |s| s.connected);
        let config = esc_core::config::Config {
            selected: true,
            heartbeat_ms: 500,
            arming_duration_ms: 100,
            ..Default::default()
        };
        c.operation(
            Operation::Configure {
                config,
                confirm_extended_range: false,
            },
            false,
        )
        .unwrap();
        wait(&c, |s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.config.heartbeat_ms == 500)
        });
        c.operation(Operation::Esc(Command::Arm), true).unwrap();
        wait(&c, |s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::Arming)
        });
        thread::sleep(Duration::from_millis(120));
        c.operation(Operation::Esc(Command::ConfirmArmed), true)
            .unwrap();
        wait(&c, |s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::Ready)
        });
        c.operation(Operation::Esc(Command::Ramp(1100, 10000)), true)
            .unwrap();
        wait(&c, |s| s.telemetry.as_ref().is_some_and(|t| t.ramping));
        c.heartbeat(false).unwrap();
        wait(&c, |s| {
            s.telemetry
                .as_ref()
                .is_some_and(|t| t.state == State::Disarmed && !t.ramping && t.pulse_us == 1000)
        });
        c.heartbeat(true).unwrap();
        thread::sleep(Duration::from_millis(300));
        assert_eq!(c.view().telemetry.unwrap().state, State::Disarmed);
        c.disconnect();
        c.wait_closed().unwrap();
    }
    #[test]
    fn experiment_completes_observations_and_stop_is_terminal() {
        let store = store();
        let c = Connection::connect("simulator", false, store.clone()).unwrap();
        wait(&c, |s| s.connected);
        let mut e = crate::experiments::templates().remove(0);
        e.steps = vec![
            Step::Observe {
                prompt: "Record a simulated observation".into(),
            },
            Step::Stop,
            Step::Disarm,
            Step::EnablePwm,
        ];
        c.start(e, true).unwrap();
        wait(&c, |s| s.experiment.waiting.is_some());
        c.resume("simulated only".into(), "no physical beeps".into(), false)
            .unwrap();
        wait(&c, |s| {
            !s.experiment.active && s.experiment.record.is_some()
        });
        assert_eq!(c.view().telemetry.unwrap().state, State::EmergencyStop);
        let results = store.results().unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].simulated);
        assert_eq!(results[0].observations.len(), 1);
        c.disconnect();
        c.wait_closed().unwrap();
    }
}
