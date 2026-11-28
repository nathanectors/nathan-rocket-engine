use esc_core::{
    command::Command as C,
    config::{pulse_to_duty, Mode},
    Esc, State,
};
fn exec(e: &mut Esc, s: &str, t: u64) -> Result<&'static str, &'static str> {
    e.execute(C::parse(s)?, t)
}
fn configured(mode: &str) -> Esc {
    let mut e = Esc::new();
    e.boot_complete();
    exec(&mut e, &format!("SET MODE {mode}"), 0).unwrap();
    e
}
fn armed() -> Esc {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "ARM", 0).unwrap();
    exec(&mut e, "HEARTBEAT", 2000).unwrap();
    exec(&mut e, "CONFIRM_ARMED", 3000).unwrap();
    e
}
#[test]
fn pulse_conversion() {
    assert_eq!(pulse_to_duty(1000, 50, 16), Ok(3277));
    assert_eq!(pulse_to_duty(1500, 50, 16), Ok(4915));
    assert_eq!(pulse_to_duty(2000, 50, 16), Ok(6554));
    for bits in [0, 21, 255] {
        assert!(pulse_to_duty(1000, 50, bits).is_err());
    }
    assert!(pulse_to_duty(u32::MAX, u32::MAX, 16).is_err());
    assert!(pulse_to_duty(20000, 50, 16).is_err());
    assert!(pulse_to_duty(1000, 0, 16).is_err());
    assert!(pulse_to_duty(999999, 1, 16).is_err());
    assert!(pulse_to_duty(19999, 50, 1).is_err());
}
#[test]
fn parser_rejects_invalid_input() {
    for s in [
        "",
        "PWM",
        "PWM -1",
        "PWM +1",
        "PWM 2.3",
        "PWM 4294967296",
        "STOP now",
        "FREQ NaN",
        "RAMP 1000",
        "SET MODE OTHER",
    ] {
        assert!(C::parse(s).is_err(), "{s}");
    }
    assert_eq!(C::parse(" pwm 1000\r\n"), Ok(C::Pwm(1000)));
}
#[test]
fn boot_never_arms() {
    let mut e = Esc::new();
    assert_eq!(e.state(), State::Boot);
    assert!(!e.signal());
    e.boot_complete();
    assert!(exec(&mut e, "ARM", 0).is_err());
    assert!(exec(&mut e, "SIGNAL ON", 0).is_err());
    assert!(exec(&mut e, "PWM 1050", 0).is_err());
}
#[test]
fn physical_confirmation_is_required() {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "ARM", 0).unwrap();
    assert!(exec(&mut e, "CONFIRM_ARMED", 1).is_err());
    for t in [2000, 4000, 6000] {
        exec(&mut e, "HEARTBEAT", t).unwrap();
    }
    assert_eq!(e.state(), State::Arming);
    assert!(exec(&mut e, "PWM 1050", 6001).is_err());
    exec(&mut e, "CONFIRM_ARMED", 6002).unwrap();
    assert_eq!(e.state(), State::Ready);
}
#[test]
fn transitions_and_restricted_motion() {
    let mut e = armed();
    assert!(exec(&mut e, "PWM 1101", 3001).is_err());
    exec(&mut e, "PWM 1050", 3002).unwrap();
    assert_eq!(e.state(), State::Running);
    exec(&mut e, "PWM 1000", 3003).unwrap();
    assert_eq!(e.state(), State::Ready);
    for cmd in ["FREQ 100", "SET MODE BIDIRECTIONAL"] {
        assert!(exec(&mut e, cmd, 3004).is_err());
    }
    exec(&mut e, "DISARM", 3005).unwrap();
    assert_eq!(e.pulse(), 1000);
    assert!(exec(&mut e, "FREQ 100", 3006).is_err());
    exec(&mut e, "SIGNAL OFF", 3007).unwrap();
    exec(&mut e, "FREQ 100", 3008).unwrap();
}
#[test]
fn stop_during_ramp_latches() {
    let mut e = armed();
    exec(&mut e, "RAMP 1100 2000", 3001).unwrap();
    e.tick(4001);
    assert_eq!(e.pulse(), 1050);
    exec(&mut e, "STOP", 4002).unwrap();
    assert_eq!(e.state(), State::EmergencyStop);
    assert!(!e.ramping());
    assert_eq!(e.pulse(), 1000);
    e.tick(5000);
    assert_eq!(e.pulse(), 1000);
    assert!(exec(&mut e, "ARM", 5001).is_err());
    exec(&mut e, "DISARM", 5002).unwrap();
    assert_eq!(e.state(), State::Disarmed);
}
#[test]
fn heartbeat_stops_and_does_not_rearm() {
    let mut e = armed();
    exec(&mut e, "PWM 1100", 3001).unwrap();
    e.tick(6001);
    assert_eq!(e.state(), State::Disarmed);
    assert_eq!(e.pulse(), 1000);
    exec(&mut e, "HEARTBEAT", 6002).unwrap();
    assert_eq!(e.state(), State::Disarmed);
    assert!(exec(&mut e, "PWM 1050", 6003).is_err());
}
#[test]
fn invalid_commands_do_not_feed_heartbeat() {
    let mut e = armed();
    assert!(exec(&mut e, "PWM 2000", 5000).is_err());
    e.tick(6000);
    assert_eq!(e.state(), State::Disarmed);
}
#[test]
fn bidirectional_stop_and_range() {
    let mut e = configured("BIDIRECTIONAL");
    assert_eq!(e.config().mode, Mode::Bidirectional);
    assert_eq!(e.pulse(), 1500);
    assert_eq!(e.config().test_min, 1450);
    assert_eq!(e.config().test_max, 1550);
    exec(&mut e, "ARM", 0).unwrap();
    assert_eq!(e.pulse(), 1500);
    exec(&mut e, "HEARTBEAT", 2000).unwrap();
    exec(&mut e, "CONFIRM_ARMED", 3000).unwrap();
    exec(&mut e, "PWM 1450", 3001).unwrap();
    exec(&mut e, "STOP", 3002).unwrap();
    assert_eq!(e.pulse(), 1500);
}
#[test]
fn calibration_requires_confirmation_and_can_be_cancelled() {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "CALIBRATE", 0).unwrap();
    assert!(!e.signal());
    assert_eq!(e.pulse(), 1000);
    exec(&mut e, "CONFIRM_CALIBRATION", 100).unwrap();
    assert_eq!(e.pulse(), 2000);
    exec(&mut e, "STOP", 101).unwrap();
    e.tick(1000);
    assert_eq!(e.pulse(), 1000);
    assert!(exec(&mut e, "CONFIRM_CALIBRATION", 1001).is_err());
}
#[test]
fn calibration_timing_and_timeout() {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "CALIBRATE", 0).unwrap();
    exec(&mut e, "CONFIRM_CALIBRATION", 1).unwrap();
    for t in [2000, 3001, 5000, 6001] {
        exec(&mut e, "HEARTBEAT", t).unwrap();
    }
    assert_eq!(e.state(), State::Disarmed);
    assert_eq!(e.pulse(), 1000);
    exec(&mut e, "SIGNAL OFF", 6002).unwrap();
    exec(&mut e, "CALIBRATE", 6003).unwrap();
    e.tick(9003);
    assert_eq!(e.state(), State::Disarmed);
}
#[test]
fn extending_range_is_explicit_and_expires() {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "SET TEST_RANGE 1000 1200", 0).unwrap();
    assert_eq!(e.config().test_max, 1100);
    exec(&mut e, "CONFIRM_RANGE", 1).unwrap();
    assert_eq!(e.config().test_max, 1200);
    exec(&mut e, "SET TEST_RANGE 1000 1300", 2).unwrap();
    e.tick(10002);
    assert!(exec(&mut e, "CONFIRM_RANGE", 10003).is_err());
    assert_eq!(e.config().test_max, 1200);
}
#[test]
fn numeric_validation_is_transactional() {
    let mut e = configured("UNIDIRECTIONAL");
    for s in [
        "FREQ 0",
        "FREQ 401",
        "SET MIN 0",
        "SET MAX 999",
        "SET NEUTRAL 2500",
        "SET HEARTBEAT 0",
        "SET TEST_RANGE 1100 2000",
        "RAMP 1100 0",
    ] {
        assert!(exec(&mut e, s, 0).is_err(), "{s}");
    }
    assert_eq!(e.config().min, 1000);
    assert_eq!(e.config().frequency, 50);
}
#[test]
fn fault_requires_explicit_recovery() {
    let mut e = armed();
    e.fault();
    assert_eq!(e.state(), State::Fault);
    assert!(!e.signal());
    assert!(exec(&mut e, "ARM", 3001).is_err());
    exec(&mut e, "DISARM", 3002).unwrap();
    assert_eq!(e.state(), State::Disarmed);
}
// A deliberately simplified ESC model: low pulse plus battery present for 2s emits an armed observation.
#[test]
fn simulated_esc_startup_does_not_implicitly_confirm_firmware() {
    struct SimEsc {
        low_since: Option<u64>,
        observed: bool,
    }
    impl SimEsc {
        fn sample(&mut self, signal: bool, us: u32, now: u64) {
            if signal && us == 1000 {
                let start = *self.low_since.get_or_insert(now);
                self.observed = now - start >= 2000;
            } else {
                self.low_since = None;
                self.observed = false;
            }
        }
    }
    let mut sim = SimEsc {
        low_since: None,
        observed: false,
    };
    let mut e = configured("UNIDIRECTIONAL");
    sim.sample(e.signal(), e.pulse(), 0);
    assert!(!sim.observed);
    exec(&mut e, "ARM", 0).unwrap();
    sim.sample(e.signal(), e.pulse(), 0);
    exec(&mut e, "HEARTBEAT", 2000).unwrap();
    sim.sample(e.signal(), e.pulse(), 2000);
    assert!(sim.observed);
    e.tick(3000);
    assert_eq!(e.state(), State::Arming);
    exec(&mut e, "CONFIRM_ARMED", 3000).unwrap();
    assert_eq!(e.state(), State::Ready);
}

#[test]
fn timeout_cancels_ramp_and_calibration_high_pulse() {
    let mut e = armed();
    exec(&mut e, "RAMP 1100 10000", 3001).unwrap();
    e.tick(6001);
    assert!(!e.ramping());
    assert_eq!(e.state(), State::Disarmed);
    assert_eq!(e.pulse(), 1000);
    exec(&mut e, "SIGNAL OFF", 6002).unwrap();
    exec(&mut e, "CALIBRATE", 6003).unwrap();
    exec(&mut e, "CONFIRM_CALIBRATION", 6004).unwrap();
    assert_eq!(e.pulse(), 2000);
    e.tick(9004);
    assert_eq!(e.pulse(), 1000);
    assert_eq!(e.state(), State::Disarmed);
    e.tick(15000);
    assert_eq!(e.pulse(), 1000);
}

#[test]
fn stop_clears_pending_calibration_and_range() {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "SET TEST_RANGE 1000 1200", 0).unwrap();
    exec(&mut e, "STOP", 1).unwrap();
    exec(&mut e, "DISARM", 2).unwrap();
    assert!(exec(&mut e, "CONFIRM_RANGE", 3).is_err());
    exec(&mut e, "CALIBRATE", 4).unwrap();
    exec(&mut e, "STOP", 5).unwrap();
    assert!(!e.signal());
    assert!(exec(&mut e, "CONFIRM_CALIBRATION", 6).is_err());
}

#[test]
fn ramp_completes_exactly_and_returns_ready_at_neutral() {
    let mut e = armed();
    exec(&mut e, "RAMP 1100 1000", 3001).unwrap();
    e.tick(4001);
    assert_eq!(e.pulse(), 1100);
    assert!(!e.ramping());
    assert_eq!(e.state(), State::Running);
    exec(&mut e, "RAMP 1000 1000", 4002).unwrap();
    e.tick(5002);
    assert_eq!(e.pulse(), 1000);
    assert_eq!(e.state(), State::Ready);
}

#[test]
fn profile_edits_restore_restricted_limits_and_new_boot_forgets_confirmation() {
    let mut e = configured("UNIDIRECTIONAL");
    exec(&mut e, "SET TEST_RANGE 1000 2000", 0).unwrap();
    exec(&mut e, "CONFIRM_RANGE", 1).unwrap();
    assert_eq!(e.config().test_max, 2000);
    exec(&mut e, "SET NEUTRAL 1510", 2).unwrap();
    assert_eq!(e.config().test_max, 1100);
    exec(&mut e, "SET MIN 900", 3).unwrap();
    assert_eq!(e.pulse(), 900);
    assert_eq!(e.config().test_min, 900);
    assert_eq!(e.config().test_max, 1000);
    let fresh = Esc::new();
    assert!(!fresh.config().selected);
    assert!(!fresh.signal());
    assert_eq!(fresh.config().test_max, 1100);
}

#[test]
fn overflow_inputs_and_runtime_configuration_are_transactional() {
    let mut e = configured("UNIDIRECTIONAL");
    for s in [
        "SET MIN 4294967295",
        "SET NEUTRAL 4294967295",
        "SET MAX 4294967295",
    ] {
        assert!(exec(&mut e, s, 0).is_err());
    }
    let mut c = e.config().clone();
    c.test_max = 1200;
    assert!(e.configure(c.clone(), false).is_err());
    e.configure(c, true).unwrap();
    let mut c = e.config().clone();
    c.output_pin = 26;
    assert!(e.configure(c, true).is_err());
    exec(&mut e, "ARM", 0).unwrap();
    assert!(e.configure(e.config().clone(), true).is_err());
    e.communications_lost();
    assert_eq!(e.state(), State::Disarmed);
    assert!(!e.signal());
    exec(&mut e, "STOP", 1).unwrap();
    e.communications_lost();
    assert_eq!(e.state(), State::EmergencyStop);
}
