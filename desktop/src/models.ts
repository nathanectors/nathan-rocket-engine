export interface Battery {
  manufacturer: string;
  chemistry: string;
  cells: number;
  nominal_v: number;
  full_v: number;
  capacity_mah: number;
  advertised_c: number;
}
import type { Review, WorkflowStatus } from './ux';
export interface Config {
  min: number;
  max: number;
  neutral: number;
  frequency: number;
  mode: 'Unidirectional' | 'Bidirectional';
  selected: boolean;
  test_min: number;
  test_max: number;
  heartbeat_ms: number;
  output_pin: number;
  arming_pulse: number | null;
  arming_duration_ms: number;
  ramp_duration_ms: number;
  ramp_step_us: number;
}
export interface PeripheralStatus {
  source: string;
  pin: number;
  resolution_bits: number;
  requested_hz: number;
  readback_hz: number;
  readback_duty: number;
  expected_duty: number;
  consistent: boolean;
}
export interface Telemetry {
  peripheral?: PeripheralStatus | null;
  timestamp_ms: number;
  state: string;
  config: Config;
  signal: boolean;
  pulse_us: number;
  period_us: number;
  duty_counts: number;
  duty_percent: number;
  ramping: boolean;
  simulated: boolean;
  measured: boolean;
  watchdog_remaining_ms: number;
}
export interface Capabilities {
  pwm_capture_error?: string | null;
  device_id?: string | null;
  firmware_version: string;
  build_timestamp: string;
  git_commit: string;
  chip: string;
  protocol_version: number;
  pwm_pins: number[];
  resolution_bits: number;
  features: string[];
  simulated: boolean;
}
export interface Response {
  id: number | null;
  version: number;
  ok: boolean;
  message: string;
  telemetry: Telemetry;
  device: Capabilities | null;
}
export interface Log {
  timestamp_ms: number;
  category: string;
  level: string;
  message: string;
  response: Response | null;
}
export interface Experiment {
  name: string;
  objective: string;
  preconditions: string[];
  expected: string;
  steps: Record<string, unknown>[];
}
export interface Profile {
  battery?: Battery | null;
  device?: Capabilities | null;
  binding?: string | null;
  modified_ms?: number;
  validated_ms?: number | null;
  name: string;
  config: Config;
  verified: string[];
  unverified: string[];
  notes: string;
  review?: Review | null;
}
export interface RecordResult {
  id: string;
  started_ms: number;
  finished_ms: number | null;
  simulated: boolean;
  definition: Experiment;
  outcome: string;
  observations: { timestamp_ms: number; step: number; actual: string; beeps: string }[];
}
export interface View {
  restoring_settings?: boolean;
  selected_profile: string;
  workflow: WorkflowStatus;
  device: {
    connection_id?: number;
    connected: boolean;
    connecting: boolean;
    target: string;
    simulated: boolean;
    device: Capabilities | null;
    telemetry: Telemetry | null;
    history: Log[];
    protocol_history?: Log[];
    health?: {
      heartbeats_sent: number;
      heartbeats_ok: number;
      heartbeat_errors: number;
      last_heartbeat_ms: number | null;
      rejected_frames?: number;
    };
    gy91?: {
      environment?: {
        pressure_hpa: number | null;
        pressure_altitude_m: number | null;
        magnetic_ut: number[] | null;
        heading_deg: number | null;
        compass_status?: string | null;
      } | null;
      listening: boolean;
      motion: {
        timestamp_ms: number;
        acceleration_g: number[];
        angular_velocity_dps: number[];
        die_temperature_c: number;
      } | null;
      timestamp_ms: number;
      active: boolean;
      message: string;
      results: {
        address: number;
        register: number;
        chip_id: number | null;
        recognized: boolean;
        error: string | null;
      }[];
    } | null;
    pwm_test?: PwmTestProgress | null;
    pwm_test_pending?: boolean;
    pwm_cases?: PwmCase[];
    last_ack: number | null;
    last_command: string | null;
    error: string | null;
    heartbeat: boolean;
    experiment: {
      active: boolean;
      index: number;
      waiting: string | null;
      confirm_armed: boolean;
      calibration: boolean;
      record: RecordResult | null;
    };
  };
  job: {
    busy: boolean;
    action: string;
    status: string;
    phase: string;
    logs: string[];
    artifact: string | null;
  };
  profiles: Profile[];
  templates: Experiment[];
  experiments: Experiment[];
  results: RecordResult[];
  data_directory: string;
}
export interface Port {
  name: string;
  label: string;
  likely_esp32: boolean;
}
export const defaultConfig: Config = {
  min: 1000,
  max: 2000,
  neutral: 1500,
  frequency: 50,
  mode: 'Unidirectional',
  selected: false,
  test_min: 1000,
  test_max: 1100,
  heartbeat_ms: 3000,
  output_pin: 25,
  arming_pulse: null,
  arming_duration_ms: 3000,
  ramp_duration_ms: 1000,
  ramp_step_us: 1,
};
export function waveform(signal: boolean, pulse: number, period: number): string {
  if (!signal) return '0,68 1000,68';
  const high = Math.min(999, Math.max(1, (pulse / period) * 1000));
  return `0,68 0,12 ${high},12 ${high},68 1000,68`;
}
export function plot(
  values: number[],
  min: number,
  max: number,
  width = 800,
  height = 160,
): string {
  return values
    .map(
      (v, i) =>
        `${(i / Math.max(1, values.length - 1)) * width},${height - Math.min(1, Math.max(0, (v - min) / (max - min))) * height}`,
    )
    .join(' ');
}
export function filteredLogs(logs: Log[], query: string, errors: boolean, verbose = false): Log[] {
  const q = query.toLowerCase();
  return logs.filter(
    (l) =>
      (!errors || l.level === 'error') &&
      (verbose ||
        l.level === 'error' ||
        l.level === 'warning' ||
        !['heartbeat', 'telemetry', 'poll'].includes(l.category)) &&
      `${l.category} ${l.message}`.toLowerCase().includes(q),
  );
}
export function utc(ms: number): string {
  return new Date(ms).toISOString();
}

export interface PwmTestProgress {
  run_id: number;
  active: boolean;
  phase: string;
  completed: number;
  total: number;
  output_enabled: boolean;
  input_pin: number;
  capture_hz: number;
  verdict: string;
  message: string;
}
export interface PwmMeasurement {
  samples: number;
  high_us: number;
  low_us: number;
  period_us: number;
  frequency_hz: number;
  duty_percent: number;
  min_high_us: number;
  max_high_us: number;
  high_jitter_us: number;
  period_jitter_us: number;
  duty_count_error: number;
  missing_pulses: number;
  interruptions: number;
  invalid_edges: number;
  dropped_edges: number;
}
export interface PwmCase {
  index: number;
  requested: { frequency_hz: number; pulse_us: number };
  status: string;
  measured: PwmMeasurement | null;
  disabled_edges: number;
  disabled_high?: boolean;
  source: string;
  reason: string;
  next_action: string;
}
