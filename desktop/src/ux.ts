import type { Battery } from './acoustics';
import type { Config, Port, Telemetry } from './models';
export type WorkflowStep = 'setup' | 'configure' | 'run';
export interface Review {
  battery: Battery | null;
  records: {
    kind: string;
    timestamp_ms: number;
    config: Config;
    binding: string;
    reference: string;
    observation: string;
    notes: string;
    simulated: boolean;
  }[];
  observation: string;
  esc_model: string;
  protocol: string;
  source: string;
  reference: string;
  wiring_checked: boolean;
  signal_verified: boolean;
  stop_verified: boolean;
  arming_verified: boolean;
  outcome: string;
  observations: string;
  beeps: string;
  simulated: boolean;
}
export interface WorkflowStatus {
  step: WorkflowStep;
  setup_complete: boolean;
  configure_complete: boolean;
  run_available: boolean;
  issues: string[];
  profile_name: string | null;
  review: Review | null;
  session: number;
}
export const newReview = (): Review => ({
  battery: null,
  records: [],
  observation: 'nothing',
  esc_model: 'WANGCL 40A',
  protocol: 'PWM',
  source: 'assumption',
  reference: '',
  wiring_checked: false,
  signal_verified: false,
  stop_verified: false,
  arming_verified: false,
  outcome: 'inconclusive',
  observations: '',
  beeps: '',
  simulated: false,
});
export function compatiblePorts(ports: Port[], all = false): Port[] {
  return ports.filter(
    (p) =>
      (all || p.likely_esp32) &&
      (!p.name.startsWith('/dev/tty') ||
        !ports.some((q) => q.name === p.name.replace(/^\/dev\/tty\.?/, '/dev/cu.'))),
  );
}
export function friendlyError(value: unknown): string {
  const text = String(value);
  if (/Serial framing error|rejected serial frames|invalid UTF-8 serial frame/i.test(text))
    return 'Serial data was received but rejected. This may be a desktop/firmware encoding or frame-format problem, not a USB disconnect. Keep the ESC disconnected, restart the updated desktop and reconnect in Setup. Control remains disabled.';
  if (/requires ARM|operator-confirmed arming/.test(text) && !text.includes('3-second'))
    return 'Enable control first, then confirm that you physically observed the ESC arming.';
  if (/3-second dwell|requires ARM,/.test(text))
    return 'Give the ESC time to start. Confirm only after you observed its arming response; waiting alone is not proof.';
  if (/DISARM first|SIGNAL OFF|disarmed|signal off/i.test(text))
    return 'Disable control before changing settings. A disabled command is not a physical battery disconnect.';
  if (/Protocol mismatch|incompatible protocol|Handshake/.test(text))
    return 'This controller is not running compatible firmware. Return to Setup and install the laboratory firmware.';
  if (/timeout|communications|disconnected|No connected/i.test(text))
    return 'The controller stopped responding. Disconnect motor power, check the USB cable, and reconnect in Setup. Control will stay disabled.';
  if (/outside.*range|extended range/i.test(text))
    return 'That command is outside the permitted test range. Keep the existing conservative limits and review the settings.';
  if (/500 <= MIN/.test(text))
    return 'The stop, neutral and maximum settings must be in order, between 500 and 2500 microseconds.';
  if (/test range must contain/.test(text))
    return 'The allowed test range must include the configured stop or neutral and stay between the minimum and maximum settings. Review the parameter editor.';
  if (/invalid frequency\/pulse period/.test(text))
    return 'Use a frequency from 40 to 400 Hz, with a maximum pulse shorter than one signal period.';
  if (/invalid arming duration or ramp parameters/.test(text))
    return 'Use an arming dwell from 100 to 60,000 ms, a ramp duration from 1 to 60,000 ms, and a step from 1 to 100 microseconds.';
  if (/integer|invalid type|NaN|expected.*u\d/.test(text))
    return 'Enter whole numbers in the settings fields, then try again.';
  if (/port.*busy|resource busy|permission denied/i.test(text))
    return 'The USB connection is unavailable. Close other serial monitors, reconnect USB and refresh the device list.';
  if (/Failed:|failed to|could not/i.test(text))
    return 'The operation could not finish. Check the USB connection and Setup troubleshooting, then try again. Technical details are in Diagnostics.';
  return text;
}
export function operatingStatus(t: Telemetry | null | undefined, connected: boolean): string {
  if (!connected) return 'Controller disconnected';
  switch (t?.state) {
    case 'Arming':
      return 'Waiting for your arming confirmation';
    case 'Ready':
    case 'Running':
      return 'Control enabled';
    case 'EmergencyStop':
      return 'STOP requested · control locked';
    case 'Fault':
      return 'Controller needs attention';
    case 'Calibrating':
      return 'Diagnostic procedure active';
    default:
      return 'Control disabled';
  }
}
export function stepDescription(s: Record<string, unknown>): string {
  switch (s.type) {
    case 'configure':
      return 'Apply the reviewed controller settings';
    case 'enable_pwm':
      return 'Begin the configured ESC startup signal';
    case 'disable_pwm':
      return 'Disable the output signal';
    case 'set_pulse':
      return `Request ${s.us} microseconds within the restricted range`;
    case 'wait':
      return `Wait ${Number(s.ms) / 1000} seconds (this does not confirm arming)`;
    case 'confirm':
    case 'observe':
      return String(s.prompt);
    case 'ramp':
      return `Gradually request ${s.target_us} microseconds over ${Number(s.duration_ms) / 1000} seconds`;
    case 'stop':
      return 'Request STOP and end the procedure';
    case 'disarm':
      return 'Disable motor commands';
    case 'calibrate':
      return 'Pause for separate high-throttle calibration authorization';
    default:
      return 'Unsupported procedure step';
  }
}

export function retainEvidence(old: Config, next: Config, review: Review): Review {
  const r = { ...review };
  if (old.frequency !== next.frequency || old.output_pin !== next.output_pin) {
    r.signal_verified = r.stop_verified = r.arming_verified = false;
  }
  if (
    ['mode', 'min', 'max', 'neutral', 'test_min', 'test_max'].some(
      (k) => old[k as keyof Config] !== next[k as keyof Config],
    )
  )
    r.stop_verified = r.arming_verified = false;
  if (old.arming_pulse !== next.arming_pulse || old.arming_duration_ms !== next.arming_duration_ms)
    r.arming_verified = false;
  return r;
}
export function observationGuidance(observation: string): string {
  switch (observation) {
    case 'beeps':
      return 'Record the exact beep pattern and compare it with reliable instructions. Beeps alone do not prove arming.';
    case 'twitching':
      return 'STOP and disconnect battery power. Check motor phase connections, supply, arming and commutation. Twitching does not justify increasing throttle.';
    case 'smooth':
      return 'Record the commanded pulse separately from the observed rotation. Smooth rotation does not establish full-range limits or measured speed.';
    case 'stopped':
      return 'Request STOP. Check watchdog status, power, wiring and the acknowledgement before retrying. Never automatically resume.';
    case 'other':
      return 'STOP and describe the unexpected behaviour. Inspect the unloaded bench before a deliberate retry.';
    default:
      return 'Check signal acknowledgement, wiring, power and the ESC startup instructions. A sent command does not prove a physical response.';
  }
}
