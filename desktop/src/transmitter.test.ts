import { it, expect, vi } from 'vitest';
import { defaultConfig } from './models';
import {
  requestedPulse,
  supportedPercent,
  acousticLabel,
  throttleQueue,
  draftIssue,
} from './transmitter';
it('uses nominal percentage span while displaying the independent operating ceiling', () => {
  expect(requestedPulse(defaultConfig, 25)).toBe(1225);
  expect(supportedPercent(defaultConfig)).toBe(0);
  expect(requestedPulse({ ...defaultConfig, mode: 'Bidirectional' }, 0)).toBe(1500);
});
it('keeps continuous tones unknown rather than claiming motor rotation', () => {
  expect(acousticLabel('sustained_tonal_activity')).toBe('Unknown sound');
  expect(acousticLabel('possible_sustained_rotation')).toBe('Possible continuous rotation');
  expect(acousticLabel('startup_melody')).toBe('Beeping');
});

it('coalesces slider bursts and cancels unsent commands on STOP or loss of authority', () => {
  vi.useFakeTimers();
  const sent: number[] = [];
  let allowed = true;
  const queue = throttleQueue(
    (v) => sent.push(v),
    () => allowed,
  );
  for (let i = 0; i <= 100; i++) queue.enqueue(i);
  vi.advanceTimersByTime(200);
  expect(sent).toEqual([100]);
  queue.enqueue(75);
  queue.cancel();
  vi.advanceTimersByTime(200);
  expect(sent).toEqual([100]);
  queue.enqueue(50);
  allowed = false;
  vi.advanceTimersByTime(200);
  expect(sent).toEqual([100]);
  vi.useRealTimers();
});

it('rejects cleared and non-finite numeric drafts rather than invoking protocol defaults', () => {
  expect(draftIssue(defaultConfig)).toBeNull();
  expect(draftIssue({ ...defaultConfig, max: undefined as unknown as number })).toContain(
    'Maximum pulse',
  );
  expect(draftIssue({ ...defaultConfig, frequency: Infinity })).toContain('PWM frequency');
  expect(draftIssue({ ...defaultConfig, test_max: 1100.5 })).toContain('Operating maximum');
});

it('maps the observed start boundary and fixed ceiling monotonically', () => {
  expect(requestedPulse(defaultConfig, 0)).toBe(1000);
  expect(requestedPulse(defaultConfig, 1)).toBe(1216);
  expect(requestedPulse(defaultConfig, 100)).toBe(1252);
  expect(supportedPercent({ ...defaultConfig, test_max: 1252 })).toBe(100);
  for (let p = 2; p <= 100; p++)
    expect(requestedPulse(defaultConfig, p)).toBeGreaterThanOrEqual(
      requestedPulse(defaultConfig, p - 1),
    );
});
