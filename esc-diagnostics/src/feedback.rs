//! Pure candidate selection and result interpretation. This module cannot actuate hardware.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub key: String,
    pub title: String,
    pub variable: String,
    pub why: String,
    pub expected_learning: String,
    pub score: u8,
    pub physical: bool,
    pub battery_disconnected: bool,
    pub supported: bool,
    pub blocked_reason: Option<String>,
    pub config: Config,
    pub duration_ms: u64,
    pub provenance: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultRecord {
    pub id: String,
    pub started_ms: u64,
    pub completed_ms: u64,
    pub candidate: Candidate,
    pub context: Context,
    pub peripheral: Option<esc_protocol::PeripheralStatus>,
    pub recording: Option<String>,
    pub analysis: Option<Analysis>,
    pub observations: Vec<Observation>,
    pub outcome: String,
    pub comparison: Vec<String>,
    pub interpretation: Vec<String>,
    pub uncertainties: Vec<String>,
    pub simulated: bool,
    pub session: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub phase: String,
    pub explanation: String,
    pub candidates: Vec<Candidate>,
}
pub fn baseline(config: &Config) -> bool {
    config.validate().is_ok()
        && config.mode == Mode::Unidirectional
        && config.frequency == 50
        && config.stop() == 1000
        && config.arming_pulse.unwrap_or(config.stop()) == 1000
        && config.test_min == 1000
        && config.test_max <= 1100
}
fn key(context: &Context, kind: &str) -> String {
    let mut normalized = context.clone();
    normalized.config.selected = false;
    format!("{}:{kind}", normalized.scope())
}
pub fn plan(context: &Context, observations: &[Observation], previous: &[ResultRecord]) -> Plan {
    if !context.connected || !context.compatible {
        return Plan {
            phase: "blocked".into(),
            explanation: "Connect compatible firmware before physical planning".into(),
            candidates: vec![],
        };
    }
    if ["EmergencyStop", "Fault"].contains(&context.firmware_state.as_str()) {
        return Plan {phase:"fault_or_emergency_stop".into(),explanation:"Physical tests are blocked. Inspect the bench and explicitly recover to disarmed, signal OFF; no interrupted command resumes.".into(),candidates:vec![]};
    }
    let done = |kind: &str| {
        previous.iter().any(|r| {
            r.candidate.key == key(context, kind)
                && (r.outcome == "observed_not_physically_verified" || r.context.signal)
        })
    };
    let waveform = milestones(context, observations)
        .iter()
        .any(|m| m.id == "signal" && m.complete);
    let readback = context
        .peripheral
        .as_ref()
        .is_some_and(|p| p.matches(&context.config, context.signal, context.commanded_pulse));
    let quiet = context.firmware_state == "Disarmed" && !context.signal;
    let mut candidates = vec![];
    for (id,title,variable,why,learning,score,battery_disconnected,allowed,reason) in [
        ("signal_baseline","Measure the existing GPIO25 signal","Electrical output with ESC battery disconnected","Separate a controller output problem from ESC acceptance without powering the motor","SDK/readback changes and independent electrical capture; not ESC arming",95,true,baseline(&context.config)&&quiet,"Requires the existing conservative 50 Hz / 1000 µs capability, disarmed with signal OFF"),
        ("powered_startup","Observe response to the measured startup signal","ESC battery connection after the same fixed signal hypothesis","Keep the signal unchanged and record the powered ESC response against the unpowered baseline","Whether acoustic activity changes with power connection; meaning remains unknown",85,false,baseline(&context.config)&&quiet&&waveform&&readback,"First establish an independent waveform for these settings and consistent peripheral readback; no voltage/protocol specification is assumed"),
    ] {
        if done(id){continue;}
        candidates.push(Candidate {id:id.into(),key:key(context,id),title:title.into(),variable:variable.into(),why:why.into(),expected_learning:learning.into(),score,physical:true,battery_disconnected,supported:allowed,blocked_reason:(!allowed).then(||reason.into()),config:context.config.clone(),duration_ms:8000,provenance:"Existing validated bounded bench-test capability only; 50 Hz / 1000 µs remains an unverified ESC hypothesis. No documented alternative settings are available.".into()});
    }
    candidates.sort_by_key(|c| (std::cmp::Reverse(c.supported), std::cmp::Reverse(c.score)));
    let phase = if candidates.iter().any(|c| c.supported) {
        "waiting_for_physical_approval"
    } else {
        "physical_verification_required"
    };
    let explanation = if candidates.is_empty() {
        "Supported candidates for these conditions have already been investigated. Review independent waveform/voltage, RPM/current/temperature and applicable exact-model documentation; the planner cannot invent another safe physical setting."
    } else {
        "Software review complete. Only one bounded test is proposed per approval; no unattended physical sequence or throttle search."
    };
    Plan {
        phase: phase.into(),
        explanation: explanation.into(),
        candidates,
    }
}
pub fn interpret(result: &mut ResultRecord, previous: &[ResultRecord]) {
    result.uncertainties.extend(["Acoustic category is a candidate, not confirmed arming, measured RPM or safe operation".into(),"ESC protocol, voltage, stop/neutral and startup requirements remain limited to the actual measured/observed conditions".into()]);
    if let Some(old) = previous.iter().rev().find(|r| {
        r.context.device_id == result.context.device_id
            && (r.context.device_id.is_some()
                || r.context.identity_scope == result.context.identity_scope)
            && r.context.esc_model == result.context.esc_model
            && r.context.firmware == result.context.firmware
            && r.simulated == result.simulated
    }) {
        if old.candidate.battery_disconnected != result.candidate.battery_disconnected {
            result.comparison.push("Controlled difference: operator-approved ESC battery condition changed; signal hypothesis remained fixed".into());
        }
        let mut before_config = old.context.config.clone();
        before_config.selected = false;
        let mut after_config = result.context.config.clone();
        after_config.selected = false;
        if before_config != after_config {
            result.comparison.push("Acknowledged configuration changed; acoustic differences cannot isolate battery condition alone".into());
        }
        if let (Some(a), Some(b)) = (&old.analysis, &result.analysis) {
            let comparison = esc_audio::compare(a, b);
            result.comparison.push(format!("Compared with {}: tonal events {} → {}; pitch shift {:.0} Hz; mean event duration change {:.0} ms; patterns {}",old.id,a.beeps.len(),b.beeps.len(),comparison.mean_frequency_difference_hz,comparison.mean_duration_difference_ms,if comparison.similar {"similar"}else{"different"}));
            if let (Some(a), Some(b)) = (&a.behaviour, &b.behaviour) {
                result.comparison.push(format!("Acoustic candidate: {} ({:.0}%) → {} ({:.0}%). Correlation does not establish causation.",a.category,a.confidence*100.,b.category,b.confidence*100.));
            }
        }
    }
    if let Some(peripheral) = &result.peripheral {
        result.interpretation.push(if peripheral.matches(&result.context.config,result.context.signal,result.context.commanded_pulse){"Observed readback supports a working controller peripheral under the recorded conditions; it does not prove an electrical waveform or ESC acceptance"}else{"Readback contradicts the expected peripheral state; investigate controller output before further powered tests"}.into());
    } else {
        result.interpretation.push("Peripheral readback unavailable: no conclusion about the configured peripheral is justified".into());
    }
    let rpm = result.observations.iter().rev().find_map(|o| match o {
        Observation::Measurement {
            quantity,
            value,
            unit,
            sensor,
            independent: true,
        } if quantity == "rpm" && unit == "RPM" && value.is_finite() && !sensor.is_empty() => {
            Some((*value, sensor))
        }
        _ => None,
    });
    match (rpm,result.analysis.as_ref().and_then(|a|a.behaviour.as_ref())) {
        (Some((rpm,source)),Some(b))=>result.interpretation.push(format!("Independent imported RPM {rpm} from {source}: {} acoustic rotation candidate. Instrument/sample clock alignment must be established before validation.",if (rpm.abs()>0.)==(b.category=="possible_sustained_rotation"){"agrees with"}else{"contradicts"})),
        (None,_)=>result.uncertainties.push("No independent RPM measurement in this result; rotation is unverified".into()),_=>{}
    }
    if let Some(b) = result.analysis.as_ref().and_then(|a| a.behaviour.as_ref()) {
        result.interpretation.push(format!(
            "Acoustic candidate {} ({:.0}%): {}",
            b.category,
            b.confidence * 100.,
            b.explanation
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context() -> Context {
        Context {
            commanded_pulse: 1000,
            saved_checks: vec![],
            compatible: true,
            peripheral: Some(esc_protocol::PeripheralStatus {
                source: "SIMULATION".into(),
                pin: 25,
                resolution_bits: 16,
                requested_hz: 50,
                readback_hz: 50,
                readback_duty: 0,
                expected_duty: 0,
                consistent: true,
            }),
            working_saved: false,
            device_id: Some("test".into()),
            identity_scope: "test".into(),
            firmware: "test".into(),
            protocol: 1,
            connected: true,
            simulated: true,
            profile: "test".into(),
            esc_model: "test".into(),
            battery: None,
            config: Config::default(),
            signal: false,
            firmware_state: "Disarmed".into(),
            physically_verified: false,
            experiment_history: vec![],
        }
    }
    fn record(context: Context) -> ResultRecord {
        let candidate = plan(&context, &[], &[]).candidates[0].clone();
        ResultRecord {
            id: "test-1".into(),
            started_ms: 0,
            completed_ms: 8000,
            candidate,
            context,
            peripheral: None,
            recording: None,
            analysis: None,
            observations: vec![],
            outcome: "observed_not_physically_verified".into(),
            comparison: vec![],
            interpretation: vec![],
            uncertainties: vec![],
            simulated: true,
            session: None,
        }
    }
    #[test]
    fn stop_and_unknown_settings_are_not_candidates_for_automatic_recovery_or_search() {
        let mut c = context();
        c.firmware_state = "EmergencyStop".into();
        assert!(plan(&c, &[], &[]).candidates.is_empty());
        c.firmware_state = "Disarmed".into();
        c.config.frequency = 60;
        assert!(plan(&c, &[], &[]).candidates.iter().all(|p| !p.supported));
        c.config.frequency = 50;
        let proposed = plan(&c, &[], &[]);
        assert!(proposed.candidates[0].supported);
        assert!(proposed.candidates[0].battery_disconnected);
        assert!(!proposed.candidates[1].supported);
    }
    #[test]
    fn completed_candidate_is_not_repeated_and_selected_flag_is_not_an_experimental_variable() {
        let c = context();
        let result = record(c.clone());
        let mut selected = c;
        selected.config.selected = true;
        assert!(!plan(&selected, &[], &[result])
            .candidates
            .iter()
            .any(|p| p.id == "signal_baseline"));
        assert_eq!(plan(&selected, &[], &[]).candidates[0].config.stop(), 1000);
    }
    #[test]
    fn independent_rpm_contradicts_acoustic_candidate_without_claiming_alignment_or_validation() {
        let mut result = record(context());
        let samples = esc_audio::fixture("three", 48000);
        result.analysis =
            Some(esc_audio::analyze(&samples, 48000, esc_audio::Settings::default()).unwrap());
        result.observations.push(Observation::Measurement {
            quantity: "rpm".into(),
            value: 1200.,
            unit: "RPM".into(),
            sensor: "optical tachometer".into(),
            independent: true,
        });
        interpret(&mut result, &[]);
        assert!(result
            .interpretation
            .iter()
            .any(|s| s.contains("contradicts")));
        assert!(
            !result
                .analysis
                .unwrap()
                .behaviour
                .unwrap()
                .physical_verified
        );
    }
    #[test]
    fn comparison_names_the_changed_condition_and_preserves_acoustic_uncertainty() {
        let mut before = record(context());
        before.analysis = Some(
            esc_audio::analyze(
                &esc_audio::fixture("three", 48000),
                48000,
                esc_audio::Settings::default(),
            )
            .unwrap(),
        );
        let mut after = record(context());
        after.candidate.battery_disconnected = false;
        after.context.config.selected = true;
        after.analysis = Some(
            esc_audio::analyze(
                &esc_audio::fixture("ascending", 48000),
                48000,
                esc_audio::Settings::default(),
            )
            .unwrap(),
        );
        interpret(&mut after, &[before]);
        assert!(after
            .comparison
            .iter()
            .any(|line| line.contains("Controlled difference")));
        assert!(after
            .comparison
            .iter()
            .any(|line| line.contains("Acoustic candidate")));
        assert!(!after
            .comparison
            .iter()
            .any(|line| line.contains("Acknowledged configuration changed")));
        assert!(!after.analysis.unwrap().behaviour.unwrap().physical_verified);
    }
}
