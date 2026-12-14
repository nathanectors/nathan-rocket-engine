import type { Config, PeripheralStatus } from './models';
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
  minimum_rms: 0.004,
  noise_multiplier: 2,
  tonal_fraction: 0.35,
  minimum_beep_ms: 25,
  gap_ms: 45,
  long_beep_ms: 350,
  minimum_hz: 80,
  maximum_hz: 20000,
};
export interface Beep {
  start_ms: number;
  duration_ms: number;
  frequency_hz: number;
  silence_before_ms: number;
  long: boolean;
  confidence: number;
  snr_db: number;
}
export interface Behaviour {
  category: string;
  confidence: number;
  explanation: string;
  physical_verified: boolean;
  basis: string;
  labelled_matches: string[];
  features: {
    rms: number;
    noise_rms: number;
    active_fraction: number;
    longest_active_ms: number;
    spectral_entropy: number;
    spectral_flux: number;
    pitch_variation: number;
    harmonic_fraction: number;
    autocorrelation: number;
    amplitude_variation: number;
    episodes: number;
  };
  timeline: { start_ms: number; duration_ms: number; activity: string }[];
}
export interface Candidate {
  id: string;
  key: string;
  title: string;
  variable: string;
  why: string;
  expected_learning: string;
  score: number;
  physical: boolean;
  battery_disconnected: boolean;
  supported: boolean;
  blocked_reason: string | null;
  config: Config;
  duration_ms: number;
  provenance: string;
}
export interface ExperimentResult {
  id: string;
  started_ms: number;
  completed_ms: number;
  candidate: Candidate;
  context: DiagnosticContext;
  recording: string | null;
  analysis: Analysis | null;
  outcome: string;
  comparison: string[];
  interpretation: string[];
  uncertainties: string[];
  simulated: boolean;
  session: string | null;
}
export interface InvestigationView {
  phase: string;
  activity: string;
  busy: boolean;
  plan: { phase: string; explanation: string; candidates: Candidate[] } | null;
  results: ExperimentResult[];
  error: string | null;
}
export interface Analysis {
  behaviour?: Behaviour | null;
  sample_rate: number;
  sample_count: number;
  duration_ms: number;
  rms: number;
  noise_rms: number;
  recording_rms: number;
  peak: number;
  clipped_samples: number;
  dominant_hz: number | null;
  waveform: number[];
  spectrum: number[];
  spectrogram: { time_ms: number; db: number[] }[];
  beeps: Beep[];
  repeating_unit: number | null;
  trend: string;
  summary: string;
}
export interface RecordedObservation {
  kind: string;
  quantity?: string;
  value?: number;
  unit?: string;
  sensor?: string;
  recording?: string;
  analysis?: Analysis;
  simulated?: boolean;
  behaviour?: string;
  milestone?: string;
  confirmed?: boolean;
  source?: string;
  notes?: string;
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
  saved_checks?: RecordedObservation[];
  compatible?: boolean;
  peripheral?: PeripheralStatus | null;
  working_saved?: boolean;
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
  reference?: boolean;
  acoustic_label?: string | null;
  input_format?: string;
  input_channels?: number;
  original_analysis?: Analysis | null;
  reanalysis?: {
    finding: string;
    settings: AudioSettings;
    candidates: {
      count: number;
      score: number;
      mean_confidence: number;
      settings: AudioSettings;
      reason: string;
    }[];
  } | null;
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
  running: boolean;
  model_simulation: boolean;
  context: DiagnosticContext;
  observations: RecordedObservation[];
  results: {
    investigation: string;
    outcome: string;
    notes: string;
    source: string;
    simulated: boolean;
    timestamp_ms: number;
  }[];
  timeline: { timestamp_ms: number; kind: string; description: string; clock: string }[];
  report: {
    unknowns: {
      id: string;
      question: string;
      status: string;
      confidence: string;
      outstanding: string;
      evidence: {
        id: string;
        source_kind: string;
        source: string;
        observation: string;
        interpretation: string;
        simulated: boolean;
      }[];
    }[];
    documentation: {
      title: string;
      url: string;
      provenance: string;
      applicability: string;
      permits_parameters: boolean;
    }[];
    summary: string;
    missing: string[];
    findings: string[];
    milestones: { id: string; title: string; complete: boolean; evidence: string }[];
    first_unresolved: string;
    next_action: string;
    conclusion: string | null;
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
  candidate_trials: {
    score: number;
    accepted: boolean;
    armed: boolean;
    smooth: boolean;
    config: Config;
  }[];
}
export interface AudioView {
  controller_state: string;
  connected: boolean;
  signal_enabled: boolean;
  peripheral_configured: boolean;
  fingerprints: {
    id: string;
    description: string;
    simulated: boolean;
    recordings: string[];
    meaning: string;
  }[];
  listening: boolean;
  starting: boolean;
  analyzing: boolean;
  playing: boolean;
  automatic_finding: string | null;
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
  if (a?.behaviour?.category === 'possible_sustained_rotation')
    return 'Sound is consistent with sustained rotation: continuous periodic harmonics rather than separated beeps. Confirm the shaft is visibly rotating. This is an acoustic candidate, not measured RPM or proof of arming; it never raises throttle.';
  if (a?.behaviour?.category === 'sustained_tonal_activity')
    return 'A sustained tone is present. A stationary motor driven by the ESC can also make a continuous tone; rotation remains unconfirmed. Do not increase throttle to resolve this sound.';
  if (['possible_twitching', 'irregular_vibration'].includes(a?.behaviour?.category || ''))
    return 'Intermittent vibration or twitching is possible. STOP, disconnect the battery and inspect phase connections, battery compatibility and mechanical freedom before another test.';

  if (a && !a.beeps.length && a.rms > 0.015 && a.duration_ms > 500)
    return 'Sound is present without a stable qualifying beep. It may be background noise or irregular vibration. If the motor twitches, STOP and check phase connections, battery compatibility, signal, arming and mechanical obstruction with battery disconnected.';
  if (!a || !a.beeps.length)
    return 'No qualifying tones yet. Check the selected microphone and input level. Silence does not prove arming or a fault.';

  if (a.beeps.length === 3)
    return 'Three observed tones; their meaning is not confirmed for WANGCL. Sound does not prove arming or rotation.';
  if (a.repeating_unit)
    return `Repeating ${a.beeps.every((b) => b.long) ? 'long' : a.beeps.every((b) => !b.long) ? 'short' : 'mixed'} tones detected. Compare the timing with instructions for this exact ESC; a warning meaning is unconfirmed.`;
  if (a.trend === 'ascending' || a.trend === 'descending')
    return 'Changing pitches may sound musical, but startup and arming meanings require applicable documentation and independent observation.';
  return 'Unknown acoustic pattern. Review durations, frequencies, intervals and device events without assigning an unsupported meaning.';
}
export function waveformPoints(samples: number[]): string {
  const scale = Math.min(1, Math.max(0.001, ...samples.map((v) => Math.abs(v))));
  return samples
    .map(
      (v, i) =>
        `${(i / Math.max(1, samples.length - 1)) * 800},${40 - Math.max(-1, Math.min(1, v / scale)) * 36}`,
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
