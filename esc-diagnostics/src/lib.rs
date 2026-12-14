pub mod black_box;
pub mod feedback;
pub mod measurements;
// Deterministic, observational diagnostic planning. This crate has no transport or motor-command API.
use esc_audio::Analysis;
use esc_core::{
    command::Command,
    config::{Config, Mode},
    Esc,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Battery {
    pub manufacturer: String,
    pub chemistry: String,
    pub cells: u8,
    pub nominal_v: f32,
    pub full_v: f32,
    pub capacity_mah: u32,
    pub advertised_c: f32,
}
impl Battery {
    pub fn hrb() -> Self {
        Self {
            manufacturer: "HRB".into(),
            chemistry: "LiPo".into(),
            cells: 3,
            nominal_v: 11.1,
            full_v: 12.6,
            capacity_mah: 6000,
            advertised_c: 50.,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.manufacturer.len() > 120
            || self.chemistry.len() > 40
            || !(1..=16).contains(&self.cells)
            || !self.nominal_v.is_finite()
            || !self.full_v.is_finite()
            || self.nominal_v <= 0.
            || self.full_v < self.nominal_v
            || self.full_v > 80.
            || self.capacity_mah == 0
            || self.capacity_mah > 100000
            || !self.advertised_c.is_finite()
            || !(0.1..=300.).contains(&self.advertised_c)
        {
            Err("Enter plausible battery specifications; these are not measured voltage, current or health.".into())
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Context {
    #[serde(default)]
    pub commanded_pulse: u32,
    #[serde(default)]
    pub saved_checks: Vec<Observation>,
    #[serde(default)]
    pub compatible: bool,
    #[serde(default)]
    pub peripheral: Option<esc_protocol::PeripheralStatus>,
    #[serde(default)]
    pub working_saved: bool,
    pub device_id: Option<String>,
    #[serde(default)]
    pub identity_scope: String,
    pub firmware: String,
    pub protocol: u16,
    pub connected: bool,
    pub simulated: bool,
    pub profile: String,
    pub esc_model: String,
    pub battery: Option<Battery>,
    pub config: Config,
    pub signal: bool,
    pub firmware_state: String,
    pub physically_verified: bool,
    #[serde(default)]
    pub experiment_history: Vec<String>,
}
impl Context {
    pub fn scope(&self) -> String {
        let mut config = self.config.clone();
        config.selected = false;
        format!(
            "{:?}:{}:{}:{}:{}:{:?}:{:?}",
            self.device_id
                .clone()
                .unwrap_or_else(|| self.identity_scope.clone()),
            self.firmware,
            self.protocol,
            self.simulated,
            self.esc_model,
            config,
            self.battery
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Observation {
    ExternalCheck {
        milestone: String,
        confirmed: bool,
        source: String,
        notes: String,
    },
    Operator {
        behaviour: String,
        notes: String,
    },
    Acoustic {
        recording: String,
        analysis: Analysis,
        simulated: bool,
        related_events: Vec<String>,
    },
    Measurement {
        quantity: String,
        value: f64,
        unit: String,
        sensor: String,
        independent: bool,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestResult {
    pub investigation: String,
    pub scope: String,
    pub outcome: String,
    pub notes: String,
    pub source: String,
    pub simulated: bool,
    pub timestamp_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub title: String,
    pub why: String,
    pub variables: Vec<String>,
    pub supports: String,
    pub contradicts: String,
    pub safety: Vec<String>,
    pub expected_learning: String,
    pub effort: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hypothesis {
    pub id: String,
    pub description: String,
    pub supporting: Vec<String>,
    pub contradictory: Vec<String>,
    pub confidence: String,
    pub questions: Vec<String>,
    pub documentation: Vec<String>,
    pub next: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recommendation {
    pub draft: Config,
    pub reason: String,
    pub evidence: Vec<String>,
    pub provenance: String,
    pub simulation_valid: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    #[serde(default)]
    pub unknowns: Vec<black_box::Unknown>,
    #[serde(default)]
    pub documentation: Vec<black_box::Documentation>,
    #[serde(default)]
    pub findings: Vec<String>,
    #[serde(default)]
    pub milestones: Vec<Milestone>,
    #[serde(default)]
    pub first_unresolved: String,
    #[serde(default)]
    pub next_action: String,
    #[serde(default)]
    pub conclusion: Option<String>,
    pub summary: String,
    pub missing: Vec<String>,
    pub hypotheses: Vec<Hypothesis>,
    pub proposals: Vec<Proposal>,
    pub recommendation: Option<Recommendation>,
    pub acoustic_comparisons: Vec<esc_audio::Comparison>,
    pub verification: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineEvent {
    pub timestamp_ms: u64,
    pub kind: String,
    pub description: String,
    pub clock: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub timeline: Vec<TimelineEvent>,
    #[serde(default)]
    pub model_simulation: bool,
    #[serde(default)]
    pub candidate_trials: Vec<simulation::Trial>,
    #[serde(default)]
    pub running: bool,
    pub id: String,
    pub started_ms: u64,
    pub modified_ms: u64,
    pub context: Context,
    pub observations: Vec<Observation>,
    pub results: Vec<TestResult>,
    pub report: Report,
    pub history: Vec<Context>,
    #[serde(default)]
    pub archived_observations: Vec<Observation>,
}
fn proposal(
    id: &str,
    title: &str,
    why: &str,
    variables: &[&str],
    supports: &str,
    contradicts: &str,
) -> Proposal {
    Proposal {id:id.into(),title:title.into(),why:why.into(),variables:variables.iter().map(|s|s.to_string()).collect(),supports:supports.into(),contradicts:contradicts.into(),safety:vec!["STOP and disconnect motor battery before inspecting wiring or mechanics.".into(),"Unloaded, secured bench only. No automatic commands, arming, sweeps or range extension.".into()],expected_learning:format!("Distinguish {supports} from {contradicts}."),effort:"Read-only inspection / operator observation".into()}
}
pub fn evaluate(context: &Context, observations: &[Observation], results: &[TestResult]) -> Report {
    let combined: Vec<_> = observations
        .iter()
        .chain(context.saved_checks.iter())
        .cloned()
        .collect();
    let observations = combined.as_slice();
    let scope = context.scope();
    let scoped: Vec<_> = results
        .iter()
        .filter(|r| r.scope == scope && r.simulated == context.simulated)
        .collect();
    let completed = |id: &str| scoped.iter().any(|r| r.investigation == id);
    let mut investigations=vec![
        proposal("connection","Check USB connection and firmware status","Communications must be available before comparing acknowledged settings.",&[],"a connection or firmware issue","a stable compatible connection"),
        proposal("phases","Inspect all three motor phase connections","Twitching can result from an open phase; raising throttle does not resolve a loose or broken connection.",&[],"a missing, damaged or loose phase connection","all three connections verified intact with power disconnected"),
        proposal("mechanical","Inspect unloaded motor for obstruction","Mechanical obstruction can cause irregular vibration. Inspect with battery disconnected.",&[],"binding or obstruction","unloaded rotor mechanically clear"),
        proposal("battery","Check battery against ESC and motor documentation","Entered 3S / 11.1 V / 50C specifications do not prove compatibility, available current or battery health.",&[],"battery or supply incompatibility","documented compatible supply and sound connections"),
        proposal("signal","Measure the PWM signal independently","Acknowledged parameters and calculated duty are not a physical measurement at the ESC input.",&["frequency","min","neutral","test_min","test_max"],"missing, distorted or incompatible signal","measured timing and logic levels accepted by this ESC"),
        proposal("documentation","Find instructions for the exact ESC and motor","Do not transfer another ESC's beep codes, cell-count tones or arming parameters to an unidentified WANGCL.",&["mode","frequency","arming_pulse","arming_duration_ms"],"an undocumented or incompatible configuration","applicable documented configuration"),
        proposal("arming","Compare actual startup response with documented arming requirements","Sound, ACK, silence and elapsed time alone cannot prove arming.",&["arming_pulse","arming_duration_ms","min","neutral"],"incorrect startup requirements or sequence","recorded physical arming consistent with applicable instructions"),
        proposal("acoustic","Capture or compare a labelled acoustic recording","Measure beep count, duration, frequency and intervals while preserving unknown meaning.",&[],"a repeatable acoustic pattern correlated with device events","no repeatable pattern or no reliable tone detection"),
    ];
    let mut missing = vec![];
    if !context.connected {
        missing.push("Compatible controller connection".into());
    }
    if context.device_id.is_none() {
        missing.push(
            "Stable controller identity; historical evidence cannot be automatically reused".into(),
        );
    }
    if context.battery.is_none() {
        missing.push("Battery specifications and compatibility reference".into());
    }
    if !completed("documentation") {
        missing.push("Applicable ESC documentation / bench reference".into());
    }
    let twitching = observations
        .iter()
        .any(|o| matches!(o,Observation::Operator {behaviour,..} if behaviour=="twitching"));
    let recordings: Vec<_> = observations
        .iter()
        .filter_map(|o| {
            if let Observation::Acoustic {
                analysis,
                simulated,
                ..
            } = o
            {
                (*simulated == context.simulated).then_some(analysis)
            } else {
                None
            }
        })
        .collect();
    investigations.extend([
        proposal("peripheral","Check PWM peripheral reporting","A firmware ACK describes software intent. Read back LEDC frequency and duty before interpreting ESC behavior.",&["frequency"],"missing or inconsistent peripheral configuration","consistent SDK peripheral readback"),
        proposal("voltage","Check ESC input logic compatibility","ESP32 outputs 3.3 V logic. It must not be assumed acceptable because the ESC includes a 5 V BEC.",&[],"incompatible signal voltage","independently established logic compatibility"),
        proposal("mode","Check the documented ESC mode","Unidirectional and bidirectional neutral hypotheses are not interchangeable.",&["mode","neutral"],"incorrect operating mode","applicable mode documented for this ESC"),
        proposal("damage","Inspect ESC and motor after basic checks","Only after power, wiring, signal, mechanics and arming evidence can damage be investigated meaningfully.",&[],"damaged ESC or motor","independently working ESC and motor"),
    ]);
    let silent = recordings
        .iter()
        .any(|a| a.duration_ms > 500. && a.beeps.is_empty());
    let bad_peripheral = context
        .peripheral
        .as_ref()
        .is_none_or(|p| !p.matches(&context.config, context.signal, context.commanded_pulse));
    let order = if !context.connected {
        vec![
            "connection",
            "phases",
            "battery",
            "signal",
            "documentation",
            "arming",
            "acoustic",
            "mechanical",
        ]
    } else if twitching {
        vec![
            "phases",
            "mechanical",
            "battery",
            "signal",
            "documentation",
            "arming",
            "acoustic",
        ]
    } else {
        vec![
            "documentation",
            "battery",
            "signal",
            "arming",
            "acoustic",
            "phases",
            "mechanical",
        ]
    };
    let mut order = order;
    if bad_peripheral && context.connected {
        order.retain(|v| *v != "peripheral");
        order.insert(0, "peripheral");
    }
    if silent {
        order.retain(|v| *v != "acoustic");
        order.insert(0, "acoustic");
    }
    order.extend(["voltage", "mode", "damage"]);
    let proposals = order
        .into_iter()
        .filter(|id| !completed(id))
        .filter_map(|id| investigations.iter().find(|p| p.id == id).cloned())
        .collect::<Vec<_>>();
    let mut hypotheses = vec![];
    for p in &investigations {
        let supporting: Vec<_> = scoped
            .iter()
            .filter(|r| r.investigation == p.id && r.outcome == "supports")
            .map(|r| format!("{} [{}]", r.notes, r.source))
            .collect();
        let contradictory: Vec<_> = scoped
            .iter()
            .filter(|r| r.investigation == p.id && r.outcome == "contradicts")
            .map(|r| format!("{} [{}]", r.notes, r.source))
            .collect();
        let mut h = Hypothesis {
            id: p.id.clone(),
            description: p.supports.clone(),
            confidence: if !supporting.is_empty() && contradictory.is_empty() {
                "supported by recorded evidence"
            } else if !contradictory.is_empty() && supporting.is_empty() {
                "evidence against"
            } else {
                "unverified possibility"
            }
            .into(),
            supporting,
            contradictory,
            questions: if completed(&p.id) {
                vec![]
            } else {
                vec![p.expected_learning.clone()]
            },
            documentation: scoped
                .iter()
                .filter(|r| r.investigation == p.id && !r.source.is_empty())
                .map(|r| r.source.clone())
                .collect(),
            next: (!completed(&p.id)).then(|| p.title.clone()),
        };
        if p.id == "signal" && !context.signal {
            h.supporting.push("Firmware currently reports signal OFF; this is expected while disarmed and does not prove a wiring fault.".into());
        }
        if p.id == "phases" && twitching {
            h.supporting.push("Operator reports twitching. This is compatible with several causes; it does not identify a missing phase.".into());
        }
        if p.id == "peripheral" && !bad_peripheral {
            h.contradictory.push("Current SDK readback matches acknowledged frequency/duty. This argues against a peripheral configuration mismatch, not against a wiring or ESC-input fault.".into());
        }
        if ["phases", "mechanical"].contains(&p.id.as_str()) {
            for a in &recordings {
                if let Some(b) = a.behaviour.as_ref().filter(|b| {
                    ["possible_twitching", "irregular_vibration"].contains(&b.category.as_str())
                }) {
                    h.supporting.push(format!("Weak acoustic indication: {} (score {:.0}/100). Compatible with several causes or unrelated background activity; does not identify a phase or mechanical defect.",b.category,b.confidence*100.));
                }
            }
        }
        if p.id == "acoustic" {
            for a in &recordings {
                if let Some(b) = &a.behaviour {
                    h.supporting.push(format!(
                        "Acoustic candidate {} (score {:.0}/100); {}",
                        b.category,
                        b.confidence * 100.,
                        b.explanation
                    ));
                }
                h.supporting.push(format!(
                    "{} tonal segments; pitch {}; repetition {:?}. Meaning remains unconfirmed.",
                    a.beeps.len(),
                    a.trend,
                    a.repeating_unit
                ));
            }
        }
        hypotheses.push(h);
    }
    for hypothesis in &mut hypotheses {
        let measured = observations.iter().any(|o| match o {
            Observation::Measurement {
                quantity,
                value,
                independent,
                sensor,
                ..
            } if *independent && !sensor.is_empty() && value.is_finite() => {
                match hypothesis.id.as_str() {
                    "phases" => quantity == "phase_continuity" && *value == 0.,
                    "mechanical" => quantity == "rotor_obstruction" && *value > 0.,
                    "battery" => {
                        quantity == "battery_voltage"
                            && context.battery.as_ref().is_some_and(|b| {
                                *value > b.full_v as f64 + 0.2 || *value < b.nominal_v as f64 * 0.75
                            })
                    }
                    _ => false,
                }
            }
            _ => false,
        });
        let peripheral_fault = hypothesis.id == "peripheral"
            && context.peripheral.as_ref().is_some_and(|p| {
                !p.matches(&context.config, context.signal, context.commanded_pulse)
            });
        if measured || peripheral_fault {
            hypothesis.confidence = "supported by direct diagnostic evidence".into();
            hypothesis.supporting.push(
                "Collected independent measurement or inconsistent peripheral readback".into(),
            );
        }
    }
    hypotheses.sort_by_key(|h| {
        if h.confidence.contains("direct diagnostic") {
            0
        } else if h.confidence == "supported by recorded evidence" {
            1
        } else if h.confidence == "evidence against" {
            3
        } else {
            2
        }
    });
    let milestones = milestones(context, observations);
    let first_unresolved = milestones
        .iter()
        .find(|m| !m.complete)
        .map(|m| m.title.clone())
        .unwrap_or_else(|| "All diagnostic milestones recorded".into());
    let mut findings=vec![format!("Controller {}. Firmware {}.",if context.connected {"connected"} else {"disconnected"},if context.compatible {"compatible"} else {"not confirmed"}),signal_reason(context),format!("Acknowledged {} Hz, stop {} µs, range {}–{} µs, arming dwell {} ms. These are commands/configuration, not independent measurements.",context.config.frequency,context.config.stop(),context.config.test_min,context.config.test_max,context.config.arming_duration_ms)];
    if let Some(p) = &context.peripheral {
        findings.push(format!(
            "{}: {} Hz / {} duty counts; expected {}. Consistent: {}.",
            p.source, p.readback_hz, p.readback_duty, p.expected_duty, p.consistent
        ));
    } else {
        findings.push("Firmware has no peripheral readback. Its ACK cannot establish LEDC configuration; inspect the updated firmware in Setup without automatic flashing.".into());
    }
    for a in &recordings {
        findings.push(format!("Audio: {} samples, peak {:.5}, recording RMS {:.5}, {} tonal segments. No beep meaning or ESC arming inferred.",a.sample_count,a.peak,a.recording_rms,a.beeps.len()));
    }
    let conclusion = hypotheses
        .iter()
        .find(|h| h.confidence.contains("direct diagnostic"))
        .map(|h| h.description.clone());
    let next_action = if silent {
        "Automatically reanalyse recorded audio; if capture is silent, choose the correct microphone and make a sound.".into()
    } else {
        proposals
            .first()
            .map(|p| p.title.clone())
            .unwrap_or_else(|| {
                "Review the findings; do not repeat a failed test without new evidence.".into()
            })
    };
    let recommendation = if !context.physically_verified
        && (context.config.test_min == context.config.test_max
            || (context.config.mode == Mode::Unidirectional && context.config.min != 1000))
    {
        let draft = Config {
            mode: context.config.mode,
            test_min: if context.config.mode == Mode::Bidirectional {
                1450
            } else {
                1000
            },
            test_max: if context.config.mode == Mode::Bidirectional {
                1550
            } else {
                1100
            },
            ..Config::default()
        };
        let mut esc = Esc::new();
        let _ = esc.execute(Command::Disarm, 0);
        let valid = esc.configure(draft.clone(), false).is_ok();
        Some(Recommendation {draft,reason:"The stop or restricted bounds appear to have been changed during troubleshooting. Restore experimental startup defaults as an editable draft, then verify against this ESC's instructions. This is not a throttle increase or proven ESC configuration.".into(),evidence:vec![format!("Acknowledged stop {} µs; test range {}–{} µs",context.config.stop(),context.config.test_min,context.config.test_max)],provenance:"unverified_hypothesis; simulated firmware-policy check only".into(),simulation_valid:valid})
    } else {
        None
    };
    Report {unknowns:black_box::characterize(context,observations),documentation:black_box::documentation(),findings,milestones,first_unresolved,next_action,conclusion,summary:if twitching {"Stop physical testing. Twitching has multiple possible causes; inspect the lowest-risk evidence first."} else {"Inspect the next missing evidence. No acoustic pattern or timed wait proves physical arming."}.into(),missing,hypotheses,proposals,recommendation,acoustic_comparisons:recordings.windows(2).map(|w|esc_audio::compare(w[0],w[1])).collect(),verification:if context.simulated {"SIMULATION ONLY — never physical validation"} else {"Diagnostic hypotheses only — physical profile verification remains separate"}.into()}
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scenario {
    IncorrectArming,
    MissingSignal,
    RepeatingWarning,
    IncompatibleConfiguration,
    MissingPhase,
    SuccessfulStartup,
    CommunicationFailure,
    MissingPwm,
    IncorrectSignalConfiguration,
    UndetectedAcoustic,
    SmoothRotation,
}
pub mod simulation;
pub fn simulate(context: Context, scenario: Scenario) -> Session {
    simulation::run(context, scenario)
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
                source: "simulated test readback".into(),
                pin: 25,
                resolution_bits: 16,
                requested_hz: 50,
                readback_hz: 50,
                expected_duty: 0,
                readback_duty: 0,
                consistent: true,
            }),
            working_saved: false,
            device_id: Some("test".into()),
            identity_scope: "test-session".into(),
            firmware: "1".into(),
            protocol: 1,
            connected: true,
            simulated: false,
            profile: "WANGCL".into(),
            esc_model: "WANGCL 40A".into(),
            battery: Some(Battery::hrb()),
            config: Config::default(),
            signal: false,
            firmware_state: "Disarmed".into(),
            physically_verified: false,
            experiment_history: vec![],
        }
    }
    #[test]
    fn all_scenarios_complete_without_repeating_or_physical_validation() {
        for s in [
            Scenario::IncorrectArming,
            Scenario::MissingSignal,
            Scenario::RepeatingWarning,
            Scenario::IncompatibleConfiguration,
            Scenario::MissingPhase,
            Scenario::SuccessfulStartup,
            Scenario::CommunicationFailure,
        ] {
            let session = simulate(context(), s);
            let mut ids = std::collections::HashSet::new();
            assert!(session.results.iter().all(|r| ids.insert(&r.investigation)));
            assert!(session.report.proposals.is_empty());
            assert!(session.context.simulated);
            assert!(!session.context.physically_verified);
        }
    }
    #[test]
    fn twitching_prioritizes_inspection_not_throttle() {
        let c = context();
        let r = evaluate(
            &c,
            &[Observation::Operator {
                behaviour: "twitching".into(),
                notes: String::new(),
            }],
            &[],
        );
        assert_eq!(r.proposals[0].id, "phases");
        assert!(r.recommendation.is_none());
        assert!(r.proposals.iter().all(|p| !p.safety.is_empty()));
    }
    #[test]
    fn scope_changes_revalidate_but_unchanged_memory_does_not_repeat() {
        let mut c = context();
        let r = TestResult {
            investigation: "documentation".into(),
            scope: c.scope(),
            outcome: "contradicts".into(),
            notes: "Reference checked".into(),
            source: "manual".into(),
            simulated: false,
            timestamp_ms: 1,
        };
        assert!(!evaluate(&c, &[], std::slice::from_ref(&r))
            .proposals
            .iter()
            .any(|p| p.id == "documentation"));
        c.firmware = "2".into();
        assert!(evaluate(&c, &[], &[r])
            .proposals
            .iter()
            .any(|p| p.id == "documentation"));
    }
    #[test]
    fn recommendation_is_hypothesis_and_passes_existing_simulated_policy() {
        let c = Context {
            config: Config {
                min: 1400,
                test_min: 1400,
                test_max: 1400,
                ..Config::default()
            },
            ..context()
        };
        let r = evaluate(&c, &[], &[]).recommendation.unwrap();
        assert!(r.simulation_valid);
        assert_eq!(r.draft.min, 1000);
        assert!(r.provenance.contains("unverified"));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Milestone {
    pub id: String,
    pub title: String,
    pub complete: bool,
    pub evidence: String,
}
pub fn signal_reason(context: &Context) -> String {
    if context.signal {
        return "Firmware requests PWM ON. Peripheral readback and independent measurement are separate checks.".into();
    }
    match context.firmware_state.as_str() {
        "EmergencyStop"=>"PWM is OFF because emergency STOP is latched. No automatic recovery or rearming.".into(),
        "Fault"=>"PWM is OFF because firmware reported a fault. Inspect before explicit recovery.".into(),
        "Disarmed"|"Boot"=>"PWM is OFF because the controller is disarmed. Connecting USB or applying configuration does not emit an arming pulse or prove ESC acceptance.".into(),
        _=>"Firmware reports PWM OFF. Check signal state and communications; do not assume the ESC receives PWM.".into(),
    }
}
pub fn milestones(context: &Context, observations: &[Observation]) -> Vec<Milestone> {
    let check = |kind: &str| {
        observations
            .iter()
            .rev()
            .find_map(|o| {
                if let Observation::ExternalCheck {
                    milestone,
                    confirmed,
                    source,
                    ..
                } = o
                {
                    (milestone == kind && !source.trim().is_empty()).then_some(*confirmed)
                } else {
                    None
                }
            })
            .unwrap_or(false)
    };
    let independently_measured = |quantity: &str, unit: &str, expected: f64, tolerance: f64| {
        observations
            .iter()
            .rev()
            .find_map(|o| match o {
                Observation::Measurement {
                    quantity: q,
                    value,
                    unit: u,
                    sensor,
                    independent,
                } if q == quantity => Some(
                    *independent
                        && u == unit
                        && !sensor.is_empty()
                        && value.is_finite()
                        && (*value - expected).abs() <= tolerance,
                ),
                _ => None,
            })
            .unwrap_or(false)
    };
    let signal = check("signal")
        || independently_measured("pwm_frequency", "Hz", context.config.frequency as f64, 1.)
            && independently_measured("pwm_pulse", "us", context.config.stop() as f64, 3.);
    let evidence=[
        ("connection","ESP32 connected",context.connected,"Live transport status"),
        ("firmware","Compatible firmware confirmed",context.connected&&context.compatible,"Versioned firmware handshake"),
        ("peripheral","PWM peripheral configured",context.connected&&context.peripheral.as_ref().is_some_and(|p|p.matches(&context.config,context.signal,context.commanded_pulse)),"SDK frequency/duty readback; not electrical measurement"),
        ("signal","Signal output independently verified",signal,"Independent measurement or explicit external-check record required"),
        ("acceptance","ESC signal acceptance established",check("acceptance"),"Applicable documentation and physical observation required; tones alone do not establish acceptance"),
        ("arming","ESC arming established",check("arming"),"Independent arming observation in this session; this is not current armed status. Every enable still needs fresh confirmation"),
        ("rotation","Smooth motor rotation observed",check("rotation"),"Operator/independent sensor observation required"),
        ("saved","Working configuration saved",context.working_saved&&signal&&check("acceptance")&&check("arming")&&check("rotation"),"Working-profile persistence and independent readiness evidence required"),
    ];
    evidence
        .into_iter()
        .map(|(id, title, complete, explanation)| Milestone {
            id: id.into(),
            title: title.into(),
            complete,
            evidence: format!(
                "{}{explanation}",
                if context.simulated {
                    "SIMULATION: "
                } else {
                    ""
                }
            ),
        })
        .collect()
}

#[cfg(test)]
mod readiness_tests {
    use super::*;
    fn context() -> Context {
        simulate(
            Context {
                commanded_pulse: 1000,
                saved_checks: vec![],
                compatible: true,
                peripheral: None,
                working_saved: false,
                device_id: Some("test".into()),
                identity_scope: "test".into(),
                firmware: "test".into(),
                protocol: 1,
                connected: true,
                simulated: true,
                profile: "test".into(),
                esc_model: "virtual".into(),
                battery: None,
                config: Config::default(),
                signal: false,
                firmware_state: "Disarmed".into(),
                physically_verified: false,
                experiment_history: vec![],
            },
            Scenario::SuccessfulStartup,
        )
        .context
    }
    #[test]
    fn acknowledgement_and_ready_do_not_complete_physical_milestones() {
        let c = context();
        let r = evaluate(&c, &[], &[]);
        assert!(r.milestones[..3].iter().all(|m| m.complete));
        assert!(r.milestones[3..].iter().all(|m| !m.complete));
    }
    #[test]
    fn missing_pwm_and_quiet_audio_are_investigated_from_collected_evidence() {
        let missing = simulate(context(), Scenario::MissingPwm);
        assert!(missing
            .report
            .hypotheses
            .iter()
            .any(|h| h.id == "peripheral" && h.confidence.contains("direct diagnostic")));
        let quiet = simulate(context(), Scenario::UndetectedAcoustic);
        assert!(quiet
            .observations
            .iter()
            .any(|o| matches!(o,Observation::Acoustic{analysis,..}if analysis.beeps.len()==3)));
        let smooth = simulate(context(), Scenario::SmoothRotation);
        assert!(
            smooth
                .report
                .milestones
                .iter()
                .find(|m| m.id == "rotation")
                .unwrap()
                .complete
        );
        assert!(
            !simulate(context(), Scenario::SuccessfulStartup)
                .report
                .milestones
                .iter()
                .find(|m| m.id == "rotation")
                .unwrap()
                .complete
        );
    }
    #[test]
    fn readback_mismatch_cannot_pass_even_when_flag_claims_consistency() {
        let mut c = context();
        c.peripheral.as_mut().unwrap().readback_hz = 400;
        assert!(!evaluate(&c, &[], &[]).milestones[2].complete);
    }
    #[test]
    fn explicit_negative_observation_overrides_previous_positive() {
        let c = context();
        let mut observations = vec![];
        for confirmed in [true, false] {
            observations.push(Observation::ExternalCheck {
                milestone: "arming".into(),
                confirmed,
                source: "independent operator".into(),
                notes: String::new(),
            });
        }
        assert!(!milestones(&c, &observations)[5].complete);
    }
}
