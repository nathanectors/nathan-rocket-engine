use esc_core::config::{Config, Mode};
pub use esc_core::experiment::{Experiment, Step};
use serde::{Deserialize, Serialize};
pub fn templates() -> Vec<Experiment> {
    let titles=[("Minimum-throttle startup","Observe whether a 1000 µs hypothesis permits startup."),("Neutral-throttle startup","Test the 1500 µs bidirectional-neutral hypothesis only if protocol evidence supports it."),("Signal before power-on","Establish the low signal before the operator connects ESC power."),("Signal after power-on","Observe signal-absent startup before applying a low pulse."),("Arming duration","Compare observed arming time with the configured dwell; time never confirms physical arming."),("Minimum starting threshold","Test one chosen restricted pulse from rest. Repeat manually with small changes."),("Minimum running threshold","After starting at a confirmed restricted pulse, lower once and observe continued rotation."),("Controlled acceleration","Run one bounded ramp within the confirmed restricted range."),("Signal loss behaviour","Observe ESC behavior when output is disabled. Be ready to disconnect battery."),("Throttle calibration","Separately authorized MAX for 3s then MIN for 3s; unknown ESC protocol, possible full speed.")];
    titles.into_iter().enumerate().map(|(i,(name,objective))|{
        let mut c=Config{selected:true,..Config::default()};if i==1{c.mode=Mode::Bidirectional;c.test_min=1450;c.test_max=1550;}
        let mut steps=vec![Step::DisablePwm,Step::Configure{config:c.clone()}];
        if i==3 {steps.push(Step::Confirm{prompt:"With signal OFF, connect battery only if physically safe; record tones, then continue.".into(),confirm_armed:false});}
        if i==9 {steps.push(Step::Calibrate);steps.push(Step::Wait{ms:6500});}
        else {
            steps.push(Step::EnablePwm);
            if i==2 {steps.push(Step::Confirm{prompt:"Low signal is active. Connect battery only if safe and record startup tones.".into(),confirm_armed:false});}
            steps.push(Step::Wait{ms:c.arming_duration_ms});
            steps.push(Step::Confirm{prompt:"Confirm only if you physically observed ESC arming. Silence and elapsed time are not proof.".into(),confirm_armed:true});
            match i {5=>steps.push(Step::SetPulse{us:1010}),6=>{steps.push(Step::SetPulse{us:1050});steps.push(Step::Wait{ms:1000});steps.push(Step::SetPulse{us:1010});},7=>{steps.push(Step::Ramp{target_us:1050,duration_ms:1000});steps.push(Step::Wait{ms:1100});},8=>steps.push(Step::DisablePwm),_=>()}
        }
        // End motion before asking for observations. Keep the reviewed minimum
        // pulse and heartbeat active while the operator records the result.
        if (5..=7).contains(&i) { steps.push(Step::Wait{ms:5000}); steps.push(Step::SetPulse{us:c.stop()}); }
        steps.push(Step::Observe{prompt:"Record actual motion, timing and audible beep pattern. Simulation cannot supply physical observations.".into()});steps.push(Step::Stop);
        Experiment{name:name.into(),objective:objective.into(),preconditions:vec!["Motor secured; no propeller or driven load".into(),"Battery disconnect accessible; common ground; BEC positive insulated".into(),"Validate signal voltage and PWM timing; stop on unexpected behavior".into()],expected:"Unknown until tested. Record pass, fail or inconclusive against the objective; never infer WANGCL specifications from this template.".into(),steps}
    }).collect()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub timestamp_ms: u64,
    pub step: usize,
    pub actual: String,
    pub beeps: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub started_ms: u64,
    pub finished_ms: Option<u64>,
    pub simulated: bool,
    pub definition: Experiment,
    pub outcome: String,
    pub observations: Vec<Observation>,
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct Progress {
    pub active: bool,
    pub index: usize,
    pub waiting: Option<String>,
    pub confirm_armed: bool,
    pub calibration: bool,
    pub record: Option<RunRecord>,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_guides_validate() {
        assert_eq!(templates().len(), 10);
        for t in templates() {
            t.validate().unwrap();
        }
    }
    #[test]
    fn motor_templates_return_to_minimum_before_observation_and_retain_stop() {
        for experiment in templates().into_iter().skip(5).take(3) {
            let observation = experiment
                .steps
                .iter()
                .position(|s| matches!(s, Step::Observe { .. }))
                .unwrap();
            assert!(matches!(
                experiment.steps[observation - 1],
                Step::SetPulse { us: 1000 }
            ));
            assert!(matches!(
                experiment.steps[observation - 2],
                Step::Wait { ms: 5000 }
            ));
            assert!(matches!(experiment.steps.last(), Some(Step::Stop)));
            assert!(experiment.steps[..observation].iter().any(|s| matches!(
                s,
                Step::Confirm {
                    confirm_armed: true,
                    ..
                }
            )));
        }
    }
    #[test]
    fn invalid_steps_rejected() {
        let mut e = templates().remove(0);
        e.steps = vec![Step::Wait { ms: 60001 }];
        assert!(e.validate().is_err());
        e.steps = vec![Step::Ramp {
            target_us: 3000,
            duration_ms: 1,
        }];
        assert!(e.validate().is_err());
    }
}
