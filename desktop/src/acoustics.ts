import type { Config } from './models';
export interface Battery {
  manufacturer: string;
  chemistry: string;
  cells: number;
  nominal_v: number;
  full_v: number;
  capacity_mah: number;
  advertised_c: number;
}
export const hrbBattery = (): Battery => ({
  manufacturer: 'HRB',
  chemistry: 'LiPo',
  cells: 3,
  nominal_v: 11.1,
  full_v: 12.6,
  capacity_mah: 6000,
  advertised_c: 50,
});
export interface AudioSettings {
  minimum_rms: number;
  noise_multiplier: number;
  tonal_fraction: number;
  minimum_beep_ms: number;
  gap_ms: number;
  long_beep_ms: number;
  minimum_hz: number;
  maximum_hz: number;
}
export const audioDefaults: AudioSettings = {
  minimum_rms: 0.015,
  noise_multiplier: 3.5,
  tonal_fraction: 0.6,
  minimum_beep_ms: 60,
  gap_ms: 45,
  long_beep_ms: 350,
  minimum_hz: 180,
  maximum_hz: 8000,
};
export interface Beep {
  start_ms: number;
  duration_ms: number;
  frequency_hz: number;
  silence_before_ms: number;
  long: boolean;
}
export interface Analysis {
  sample_rate: number;
  duration_ms: number;
  rms: number;
  noise_rms: number;
  dominant_hz: number | null;
  waveform: number[];
  spectrum: number[];
  beeps: Beep[];
  repeating_unit: number | null;
  trend: string;
  summary: string;
}
export interface DiagnosticContext {
  device_id: string | null;
  firmware: string;
  protocol: number;
  connected: boolean;
  simulated: boolean;
  profile: string;
  esc_model: string;
  battery: Battery | null;
  config: Config;
  signal: boolean;
  firmware_state: string;
  physically_verified: boolean;
}
export interface Recording {
  id: string;
  timestamp_ms: number;
  start_monotonic_ms: number;
  microphone: string;
  simulated: boolean;
  label: string;
  observations: string;
  context: DiagnosticContext;
  analysis: Analysis;
  events: { offset_ms: number; timestamp_ms: number; kind: string; description: string }[];
  settings: AudioSettings;
  dropped_audio: boolean;
}
export interface Comparison {
  count_difference: number;
  mean_frequency_difference_hz: number;
  mean_duration_difference_ms: number;
  mean_interval_difference_ms: number;
  similar: boolean;
  repetition_changed: boolean;
}
export interface Proposal {
  id: string;
  title: string;
  why: string;
  variables: string[];
  supports: string;
  contradicts: string;
  safety: string[];
  expected_learning: string;
  effort: string;
}
export interface Hypothesis {
  id: string;
  description: string;
  supporting: string[];
  contradictory: string[];
  confidence: string;
  questions: string[];
  documentation: string[];
  next: string | null;
}
export interface Session {
  id: string;
  started_ms: number;
  modified_ms: number;
  context: DiagnosticContext;
  observations: unknown[];
  results: {
    investigation: string;
    outcome: string;
    notes: string;
    source: string;
    simulated: boolean;
    timestamp_ms: number;
  }[];
  report: {
    summary: string;
    missing: string[];
    hypotheses: Hypothesis[];
    proposals: Proposal[];
    recommendation: {
      draft: Config;
      reason: string;
      evidence: string[];
      provenance: string;
      simulation_valid: boolean;
    } | null;
    acoustic_comparisons: Comparison[];
    verification: string;
  };
  history: DiagnosticContext[];
}
export interface AudioView {
  listening: boolean;
  starting: boolean;
  error: string | null;
  current: Recording | null;
  saved: Recording[];
  comparison: Comparison | null;
  patterns: { name: string; verification: string; meaning: string; source: string }[];
  interpretations: string[];
  sessions: Session[];
  active_session: Session | null;
}
export function audioGuidance(a: Analysis | null): string {
  if (a && !a.beeps.length && a.rms > 0.015 && a.duration_ms > 500)
    return 'Sound is present without a stable qualifying beep. It may be background noise or irregular vibration. If the motor twitches, STOP and check phase connections, battery compatibility, signal, arming and mechanical obstruction with battery disconnected.';
  if (!a || !a.beeps.length)
    return 'No qualifying tones yet. Check the selected microphone and input level. Silence does not prove arming or a fault.';
  if (a.beeps.length === 3)
    return 'Three tones can indicate cell count on some ESCs. This is not confirmed for WANGCL, and does not prove 3S detection or successful arming.';
  if (a.repeating_unit)
    return `Repeating ${a.beeps.every((b) => b.long) ? 'long' : a.beeps.every((b) => !b.long) ? 'short' : 'mixed'} tones detected. Compare the timing with instructions for this exact ESC; a warning meaning is unconfirmed.`;
  if (a.trend === 'ascending' || a.trend === 'descending')
    return 'Changing pitches may sound musical, but startup and arming meanings require applicable documentation and independent observation.';
  return 'Unknown acoustic pattern. Review durations, frequencies, intervals and device events without assigning an unsupported meaning.';
}
export function waveformPoints(samples: number[]): string {
  return samples
    .map(
      (v, i) =>
        `${(i / Math.max(1, samples.length - 1)) * 800},${40 - Math.max(-1, Math.min(1, v)) * 36}`,
    )
    .join(' ');
}
export function commonTimeline(
  r: Recording,
): { offset_ms: number; kind: string; description: string }[] {
  return [
    ...r.events,
    ...r.analysis.beeps.map((b) => ({
      offset_ms: b.start_ms,
      kind: 'acoustic',
      description: `${b.long ? 'Long' : 'Short'} tone · ${b.frequency_hz.toFixed(0)} Hz · ${b.duration_ms.toFixed(0)} ms · preceding silence ${b.silence_before_ms.toFixed(0)} ms`,
    })),
  ].sort((a, b) => a.offset_ms - b.offset_ms);
}
