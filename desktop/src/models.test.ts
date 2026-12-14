import { describe, it, expect } from 'vitest';
import { waveform, plot, filteredLogs, utc, type Log } from './models';
describe('engineering displays', () => {
  it('shows disabled signal flat and preserves pulse/period proportions', () => {
    expect(waveform(false, 1000, 20000)).toBe('0,68 1000,68');
    expect(waveform(true, 1000, 20000)).toContain('50,12 50,68');
  });
  it('plots commanded values with finite bounds', () => {
    expect(plot([1000, 1050, 1100], 1000, 1100)).toBe('0,160 400,80 800,0');
    expect(plot([1000], 1000, 1100)).toBe('0,160');
  });
  it('filters structured error logs without mutating history', () => {
    const logs = [
      { category: 'response', level: 'error', message: 'restricted range' },
      { category: 'telemetry', level: 'info', message: 'ready' },
    ] as Log[];
    expect(filteredLogs(logs, 'RANGE', true)).toHaveLength(1);
    expect(logs).toHaveLength(2);
  });
  it('exports unambiguous timestamps', () => expect(utc(0)).toBe('1970-01-01T00:00:00.000Z'));
  it('hides routine traffic by default and keeps errors-only exact even with verbose logs', () => {
    const logs = [
      { category: 'heartbeat', level: 'info', message: 'OK' },
      { category: 'telemetry', level: 'info', message: 'unchanged' },
      { category: 'state', level: 'info', message: 'signal OFF' },
      { category: 'response', level: 'warning', message: 'capture inconclusive' },
      { category: 'response', level: 'error', message: 'hardware fault' },
    ] as Log[];
    expect(filteredLogs(logs, '', false)).toHaveLength(3);
    expect(filteredLogs(logs, '', true)).toEqual([logs[4]]);
    expect(filteredLogs(logs, '', true, true)).toEqual([logs[4]]);
    expect(filteredLogs(logs, '', false, true)).toHaveLength(5);
  });
});
