//! Black-box evidence: software intent, instrument measurements and ESC properties stay separate.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Evidence {
    pub id: String,
    pub source_kind: String,
    pub source: String,
    pub observation: String,
    pub interpretation: String,
    pub simulated: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unknown {
    pub id: String,
    pub question: String,
    pub status: String,
    pub confidence: String,
    pub evidence: Vec<Evidence>,
    pub outstanding: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Documentation {
    pub title: String,
    pub url: String,
    pub provenance: String,
    pub applicability: String,
    pub permits_parameters: bool,
}
pub fn documentation() -> Vec<Documentation> {
    vec![
 Documentation {title:"WANGCL 40A XT60 seller listing".into(),url:"https://direct-drones.com/products/wangcl-40a-brushless-esc-with-xt60-connector".into(),provenance:"seller listing, not authenticated manufacturer instructions".into(),applicability:"Brand/connector/BEC resemble the reported unit; model, PCB revision and firmware identity unconfirmed. No pulse or arming values authorized.".into(),permits_parameters:false},
 Documentation {title:"INB25926 / B0B4K39KHZ manual lead".into(),url:"https://manuals.plus/asin/B0B4K39KHZ".into(),provenance:"third-party manual aggregation; manufacturer origin not established".into(),applicability:"Candidate identifiers only. Match the physical label and obtain the original seller/manufacturer document. Generic calibration advice is not used for actuation.".into(),permits_parameters:false},
 Documentation {title:"SimonK upstream firmware project".into(),url:"https://github.com/sim-/tgy".into(),provenance:"primary firmware project, not WANGCL documentation".into(),applicability:"No MCU/PCB/firmware match established. Similar-looking ESCs do not establish firmware identity; do not flash an assumed target.".into(),permits_parameters:false},
 Documentation {title:"ZTW Beatles 40A manufacturer page".into(),url:"https://www.ztwshop.com/product/ztw-beatles-series-brushless-esc/beatles-40a-brushless-esc.html".into(),provenance:"manufacturer page for a different branded product".into(),applicability:"Excluded as WANGCL instructions. Shared 40A / 5V BEC labels do not prove identical electronics or firmware.".into(),permits_parameters:false},
]
}
pub fn characterize(context: &Context, observations: &[Observation]) -> Vec<Unknown> {
    let definitions=[("protocol","Which signal protocol does this ESC accept?","Independent waveform plus repeatable physical response; the ESP32 currently implements PWM only."),("voltage","Does this ESC accept the ESP32 signal voltage?","Measure output voltage and establish ESC input compatibility; a 5 V BEC is not an input-level specification."),("frequency","Which PWM frequencies are compatible?","Single approved, independently measured tests; no unattended frequency search."),("stop_neutral","Which pulse actually stops or neutralises this ESC?","Observe powered unloaded behavior at a known measured pulse; signal OFF or battery removal does not establish a stop pulse."),("startup","What is the reproducible power/signal startup sequence?","Correlate operator-marked battery connection, signal transitions and acoustic fingerprints."),("arming","What establishes actual arming?","Reproducible independent response and applicable instructions; no inference from dwell, firmware Ready or unknown beeps."),("audio","Which acoustic patterns recur?","Compare stable fingerprints and device events; keep their meaning unknown."),("signal_loss","What happens when the control signal is lost?","Requires a separately approved safe investigation; firmware watchdog behavior is not the ESC's signal-loss behavior."),("motor_compatibility","Are this motor, supply and ESC compatible?","Check phases, mechanical clearance and independent RPM/current/temperature evidence; no sensor readings are fabricated.")];
    definitions.into_iter().map(|(id,question,outstanding)| {
  let mut evidence=vec![];
  if ["protocol","frequency","stop_neutral","startup"].contains(&id) {evidence.push(Evidence {id:format!("software-{id}"),source_kind:"acknowledged_configuration".into(),source:context.firmware.clone(),observation:format!("Configured {:?}, {} Hz, stop {} µs, arming {:?} / {} ms, signal {}",context.config.mode,context.config.frequency,context.config.stop(),context.config.arming_pulse,context.config.arming_duration_ms,context.signal),interpretation:"Software intent only; not an established ESC specification".into(),simulated:context.simulated});}
  for (index,o) in observations.iter().enumerate() {
   let relevant=match o {
    Observation::Measurement{quantity,..}=>match id {"protocol"|"frequency"=>quantity=="pwm_frequency"||quantity=="pwm_pulse","voltage"=>quantity=="signal_voltage","stop_neutral"|"motor_compatibility"=>["rpm","motor_current","esc_temperature","motor_temperature","battery_voltage"].contains(&quantity.as_str()),_=>false},
    Observation::Acoustic{..}=>["audio","startup"].contains(&id),
    Observation::Operator{..}=>["startup","arming","stop_neutral","motor_compatibility"].contains(&id),
    Observation::ExternalCheck{milestone,..}=>match id {"arming"=>milestone=="arming","protocol"|"voltage"|"frequency"=>milestone=="acceptance","stop_neutral"=>milestone=="stop","motor_compatibility"=>milestone=="rotation",_=>false},
   };
   if !relevant {continue;}
   let (kind,source,observation,interpretation)=match o {
    Observation::Measurement{quantity,value,unit,sensor,..}=>("external_instrument",sensor.clone(),format!("{quantity}: {value} {unit}"),"Imported external measurement; calibration, probe mapping and time alignment remain explicit limitations"),
    Observation::Acoustic{recording,analysis,..}=>("acoustic_fingerprint",recording.clone(),format!("{} tones, {}",analysis.beeps.len(),analysis.trend),"Observed sound characteristics, not an ESC error code, acceptance or arming proof"),
    Observation::Operator{notes,..}=>("operator_observation","operator".into(),notes.clone(),"Actual operator report, not an automatically verified ESC property"),
    Observation::ExternalCheck{source,notes,..}=>("external_check",source.clone(),notes.clone(),"Scoped external check; do not generalise beyond the tested conditions"),
   };
   evidence.push(Evidence {id:format!("{id}-{index}"),source_kind:kind.into(),source,observation,interpretation:interpretation.into(),simulated:context.simulated});
  }
  let observed=evidence.iter().any(|e|e.source_kind!="acknowledged_configuration");
  Unknown {id:id.into(),question:question.into(),status:if observed {"evidence collected; property not generally established"}else{"unknown"}.into(),confidence:if context.simulated {"simulation only"}else if observed {"observational evidence; applicability limited"}else{"unestablished"}.into(),evidence,outstanding:outstanding.into()}
 }).collect()
}
