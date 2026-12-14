//! Virtual instrumentation and candidate trials. No host executor/transport is available here.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trial {
    pub config: Config,
    pub accepted: bool,
    pub armed: bool,
    pub smooth: bool,
    pub score: u8,
}
struct Model {
    missing_pwm: bool,
    missing_phase: bool,
    warning: bool,
    connected: bool,
    smooth: bool,
}
impl Model {
    fn trial(&self, config: Config) -> Trial {
        let mut esc = Esc::new();
        let _ = esc.execute(Command::Disarm, 0);
        let valid = esc.configure(config.clone(), false).is_ok();
        let accepted = valid
            && self.connected
            && !self.missing_pwm
            && config.frequency == 50
            && config.mode == Mode::Unidirectional;
        let armed = accepted
            && !self.warning
            && config.arming_pulse.unwrap_or(config.stop()) == 1000
            && config.arming_duration_ms >= 3000;
        let smooth = armed && self.smooth && !self.missing_phase;
        Trial {
            config,
            accepted,
            armed,
            smooth,
            score: u8::from(accepted) + 2 * u8::from(armed) + 4 * u8::from(smooth),
        }
    }
}
pub fn run(mut context: Context, scenario: Scenario) -> Session {
    let model = Model {
        missing_pwm: matches!(scenario, Scenario::MissingPwm | Scenario::MissingSignal),
        missing_phase: matches!(scenario, Scenario::MissingPhase),
        warning: matches!(scenario, Scenario::RepeatingWarning),
        connected: !matches!(scenario, Scenario::CommunicationFailure),
        smooth: matches!(scenario, Scenario::SmoothRotation),
    };
    context.simulated = true;
    context.physically_verified = false;
    context.device_id = Some("virtual-diagnostic-bench".into());
    context.compatible = model.connected;
    context.connected = model.connected;
    if matches!(scenario, Scenario::IncorrectArming) {
        context.config.arming_pulse = Some(1100);
    }
    if matches!(
        scenario,
        Scenario::IncorrectSignalConfiguration | Scenario::IncompatibleConfiguration
    ) {
        context.config.frequency = 60;
    }
    let initial = context.config.clone();
    let mut trials = vec![model.trial(initial.clone())];
    for frequency in [40, 50, 60] {
        for dwell in [100, 3000] {
            trials.push(model.trial(Config {
                frequency,
                arming_duration_ms: dwell,
                ..Config::default()
            }));
        }
    }
    let winner = trials
        .iter()
        .max_by_key(|t| (t.score, std::cmp::Reverse(t.config.frequency.abs_diff(50))))
        .unwrap()
        .clone();
    context.config = winner.config.clone();
    let mut esc = Esc::new();
    let _ = esc.execute(Command::Disarm, 0);
    let _ = esc.configure(context.config.clone(), false);
    if model.connected {
        let _ = esc.execute(Command::Arm, 0);
        for t in [1000, 2000, 3000] {
            let _ = esc.execute(Command::Heartbeat, t);
        }
        let _ = esc.execute(Command::ConfirmArmed, 3001);
    }
    if winner.smooth {
        let _ = esc.execute(Command::Pwm(context.config.stop() + 20), 3002);
    }
    context.commanded_pulse = esc.pulse();
    context.signal = esc.signal();
    context.firmware_state = format!("{:?}", esc.state());
    let duty = esc_core::config::pulse_to_duty(esc.pulse(), context.config.frequency, 16).unwrap();
    context.peripheral = Some(esc_protocol::PeripheralStatus {
        source: "SIMULATED SDK readback".into(),
        pin: 25,
        resolution_bits: 16,
        requested_hz: context.config.frequency,
        readback_hz: context.config.frequency,
        readback_duty: if model.missing_pwm { 0 } else { duty },
        expected_duty: duty,
        consistent: !model.missing_pwm,
    });
    let fixture = if model.warning {
        "warning"
    } else if matches!(scenario, Scenario::UndetectedAcoustic) {
        "quiet-short"
    } else {
        "three"
    };
    let samples = if fixture == "quiet-short" {
        let mut data = vec![0.; 4800];
        for _ in 0..3 {
            for n in 0..1440 {
                data.push(0.006 * (std::f32::consts::TAU * 16000. * n as f32 / 48000.).sin());
            }
            data.extend(vec![0.; 4800]);
        }
        data
    } else {
        esc_audio::fixture(fixture, 48000)
    };
    let acoustic = esc_audio::optimize(&samples, 48000).unwrap();
    let mut observations = vec![
        Observation::Operator {
            behaviour: if model.missing_phase {
                "twitching"
            } else {
                "synthetic bench observation"
            }
            .into(),
            notes: format!("SIMULATION scenario {scenario:?}"),
        },
        Observation::Acoustic {
            recording: "virtual-microphone".into(),
            analysis: acoustic.analysis.clone(),
            simulated: true,
            related_events: vec!["virtual input captured independently of motor transport".into()],
        },
    ];
    // These independent checks come from virtual instruments, never acoustic inference.
    if !model.missing_pwm && model.connected {
        for (quantity, value, unit) in [
            ("pwm_frequency", context.config.frequency as f64, "Hz"),
            ("pwm_pulse", context.config.stop() as f64, "us"),
        ] {
            observations.push(Observation::Measurement {
                quantity: quantity.into(),
                value,
                unit: unit.into(),
                sensor: "SIMULATED logic analyser".into(),
                independent: true,
            });
        }
    }
    observations.push(Observation::Measurement {
        quantity: "phase_continuity".into(),
        value: if model.missing_phase { 0. } else { 1. },
        unit: "bool".into(),
        sensor: "SIMULATED continuity instrument".into(),
        independent: true,
    });
    for (milestone, confirmed) in [
        ("acceptance", winner.accepted),
        ("arming", winner.armed),
        ("rotation", winner.smooth),
    ] {
        observations.push(Observation::ExternalCheck {
            milestone: milestone.into(),
            confirmed,
            source: "SIMULATED independent ESC/motor model".into(),
            notes: "Not physical hardware evidence; not inferred from tones".into(),
        });
    }
    let mut results = vec![];
    // Software measurements determine outcomes. No branch maps an investigation ID to a hidden cause ID.
    for _ in 0..32 {
        let report = evaluate(&context, &observations, &results);
        let Some(proposal) = report.proposals.first() else {
            break;
        };
        let supports = match proposal.id.as_str() {
            "connection" => !model.connected,
            "peripheral" | "signal" => model.missing_pwm,
            "phases" => model.missing_phase,
            "acoustic" => acoustic.analysis.repeating_unit.is_some(),
            "arming" => !winner.armed,
            _ => false,
        };
        results.push(TestResult {
            investigation: proposal.id.clone(),
            scope: context.scope(),
            outcome: if supports { "supports" } else { "contradicts" }.into(),
            notes: format!(
                "Virtual instrumentation: accepted {}, armed {}, smooth {}, waveform present {}",
                winner.accepted, winner.armed, winner.smooth, !model.missing_pwm
            ),
            source: "SIMULATED instruments and software candidate trials".into(),
            simulated: true,
            timestamp_ms: 0,
        });
    }
    let mut report = evaluate(&context, &observations, &results);
    report.findings.push(format!("{} software-only candidate trials; {} recovered acoustic segments; no physical commands executed",trials.len(),acoustic.analysis.beeps.len()));
    if initial != winner.config {
        report.recommendation=Some(Recommendation{draft:winner.config.clone(),reason:"Virtual ESC model responded better to this candidate. This is a simulation result, not WANGCL documentation.".into(),evidence:vec![format!("Initial score {}, selected score {}",trials[0].score,winner.score)],provenance:"simulation_only".into(),simulation_valid:true});
    }
    if report.conclusion.is_none() {
        report.conclusion = Some(
            if !model.connected {
                "Virtual communications failure"
            } else if matches!(scenario, Scenario::UndetectedAcoustic) {
                "Recorded tones recovered by offline detector optimisation"
            } else if model.warning {
                "Repeating tones measured; their physical meaning remains unknown"
            } else if winner.smooth {
                "Smooth simulated rotation observed by virtual instrumentation"
            } else if winner.armed {
                "Simulated startup established; smooth rotation still unobserved"
            } else {
                "Arming remains unestablished"
            }
            .into(),
        );
    }
    Session {
        timeline: vec![],
        model_simulation: true,
        candidate_trials: trials,
        running: false,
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
