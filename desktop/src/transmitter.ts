import type { Config, View } from './models';
export function compatible(view: View | null): boolean {
  const s = view?.device,
    d = s?.device;
  return !!(
    s?.connected &&
    d?.protocol_version === 1 &&
    d.chip === 'esp32-xtensa' &&
    d.simulated === s.simulated &&
    d.pwm_pins.includes(25) &&
    d.resolution_bits >= 16 &&
    d.features.includes('ledc') &&
    d.features.includes('operator-confirmation') &&
    d.features.includes('watchdog')
  );
}
export function requestedPulse(config: Config, percent: number): number {
  const stop = config.mode === 'Bidirectional' ? config.neutral : config.min;
  return config.mode === 'Unidirectional'
    ? percent === 0
      ? 1000
      : Math.round(1216 + (36 * (percent - 1)) / 99)
    : Math.round(stop + ((config.max - stop) * percent) / 100);
}
export function supportedPercent(config: Config): number {
  for (let percent = 100; percent >= 0; percent--) {
    const pulse = requestedPulse(config, percent);
    if (pulse >= config.test_min && pulse <= config.test_max) return percent;
  }
  return 0;
}
export function acousticLabel(category?: string): string {
  if (category === 'silence') return 'Silence';
  if (['isolated_tonal_beep', 'repeating_beep_pattern', 'startup_melody'].includes(category || ''))
    return 'Beeping';
  if (['irregular_vibration', 'possible_twitching'].includes(category || ''))
    return 'Irregular vibration';
  if (category === 'possible_sustained_rotation') return 'Possible continuous rotation';
  return 'Unknown sound';
}

/** Coalesce slider motion to five commands/second; STOP/disable cancels unsent values. */
export function throttleQueue(send: (value: number) => void, allowed: () => boolean) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending: number | undefined;
  return {
    enqueue(value: number) {
      pending = value;
      if (timer !== undefined) return;
      timer = setTimeout(() => {
        const next = pending;
        timer = undefined;
        pending = undefined;
        if (next !== undefined && allowed()) send(next);
      }, 200);
    },
    cancel() {
      if (timer !== undefined) clearTimeout(timer);
      timer = undefined;
      pending = undefined;
    },
  };
}

/** Number inputs become undefined when cleared; never let serde defaults silently replace them. */
export function draftIssue(config: Config): string | null {
  const fields: [keyof Config, string][] = [
    ['frequency', 'PWM frequency'],
    ['output_pin', 'Output GPIO'],
    ['min', 'Minimum pulse'],
    ['max', 'Maximum pulse'],
    ['neutral', 'Neutral pulse'],
    ['test_min', 'Operating minimum'],
    ['test_max', 'Operating maximum'],
    ['heartbeat_ms', 'Heartbeat timeout'],
    ['arming_duration_ms', 'Arming dwell'],
    ['ramp_duration_ms', 'Ramp duration'],
    ['ramp_step_us', 'Ramp step'],
  ];
  for (const [key, label] of fields) {
    const value = config[key];
    if (
      typeof value !== 'number' ||
      !Number.isFinite(value) ||
      !Number.isInteger(value) ||
      value < 0
    )
      return `${label} must be a whole, non-negative number.`;
  }
  if (
    config.arming_pulse != null &&
    (!Number.isFinite(config.arming_pulse) ||
      !Number.isInteger(config.arming_pulse) ||
      config.arming_pulse < 0)
  )
    return 'Startup pulse must be blank or a whole, non-negative number.';
  return null;
}
