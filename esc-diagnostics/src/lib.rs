//! Deterministic, observational diagnostic planning. This crate has no transport or motor-command API.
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
        format!(
            "{:?}:{}:{}:{}:{}:{:?}:{:?}",
            self.device_id
                .clone()
                .unwrap_or_else(|| self.identity_scope.clone()),
            self.firmware,
            self.protocol,
            self.simulated,
            self.esc_model,
            self.config,
            self.battery
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Observation {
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
    pub summary: String,
    pub missing: Vec<String>,
    pub hypotheses: Vec<Hypothesis>,
    pub proposals: Vec<Proposal>,
    pub recommendation: Option<Recommendation>,
    pub acoustic_comparisons: Vec<esc_audio::Comparison>,
    pub verification: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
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
    let scope = context.scope();
    let scoped: Vec<_> = results
        .iter()
        .filter(|r| r.scope == scope && r.simulated == context.simulated)
        .collect();
    let completed = |id: &str| {
        scoped.iter().any(|r| {
            r.investigation == id && ["supports", "contradicts"].contains(&r.outcome.as_str())
        })
    };
    let investigations=vec![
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
        if p.id == "acoustic" {
            for a in &recordings {
                h.supporting.push(format!(
                    "{} beeps; pitch {}; repetition {:?}. Meaning remains unconfirmed.",
                    a.beeps.len(),
                    a.trend,
                    a.repeating_unit
                ));
            }
        }
        hypotheses.push(h);
    }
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
    Report {summary:if twitching {"Stop physical testing. Twitching has multiple possible causes; inspect the lowest-risk evidence first."} else {"Inspect the next missing evidence. No acoustic pattern or timed wait proves physical arming."}.into(),missing,hypotheses,proposals,recommendation,acoustic_comparisons:recordings.windows(2).map(|w|esc_audio::compare(w[0],w[1])).collect(),verification:if context.simulated {"SIMULATION ONLY — never physical validation"} else {"Diagnostic hypotheses only — physical profile verification remains separate"}.into()}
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
}
pub fn simulate(mut context: Context, scenario: Scenario) -> Session {
    context.simulated = true;
    context.physically_verified = false;
    context.device_id = Some("smart-simulator".into());
    context.connected = !matches!(scenario, Scenario::CommunicationFailure);
    let fixture = if matches!(scenario, Scenario::RepeatingWarning) {
        "warning"
    } else if matches!(scenario, Scenario::SuccessfulStartup) {
        "ascending"
    } else if matches!(scenario, Scenario::MissingSignal) {
        "silence"
    } else {
        "three"
    };
    let mut analyzer = esc_audio::Analyzer::new(48000, esc_audio::Settings::default()).unwrap();
    analyzer.push(&esc_audio::fixture(fixture, 48000));
    analyzer.finish();
    let observations = vec![
        Observation::Operator {
            behaviour: if matches!(scenario, Scenario::MissingPhase) {
                "twitching"
            } else {
                "simulated observation"
            }
            .into(),
            notes: format!("Synthetic scenario: {scenario:?}"),
        },
        Observation::Acoustic {
            recording: "synthetic".into(),
            analysis: analyzer.analysis(),
            simulated: true,
            related_events: vec!["synthetic startup".into()],
        },
    ];
    let cause = match scenario {
        Scenario::IncorrectArming => "arming",
        Scenario::MissingSignal => "signal",
        Scenario::RepeatingWarning => "acoustic",
        Scenario::IncompatibleConfiguration => "documentation",
        Scenario::MissingPhase => "phases",
        Scenario::SuccessfulStartup => "",
        Scenario::CommunicationFailure => "connection",
    };
    let mut results = vec![];
    for _ in 0..10 {
        let report = evaluate(&context, &observations, &results);
        let Some(p) = report.proposals.first() else {
            break;
        };
        results.push(TestResult {
            investigation: p.id.clone(),
            scope: context.scope(),
            outcome: if p.id == cause {
                "supports"
            } else {
                "contradicts"
            }
            .into(),
            notes: format!("Synthetic fixture ground truth: {}", p.id == cause),
            source: "synthetic scenario, not a physical measurement".into(),
            simulated: true,
            timestamp_ms: results.len() as u64 * 1000,
        });
    }
    let report = evaluate(&context, &observations, &results);
    Session {
        id: "simulation".into(),
        started_ms: 0,
        modified_ms: 0,
        context,
        observations,
        results,
        report,
        history: vec![],
        archived_observations: vec![],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn context() -> Context {
        Context {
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
