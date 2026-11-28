import { describe, it, expect } from 'vitest';
import {
  audioGuidance,
  waveformPoints,
  commonTimeline,
  hrbBattery,
  type Recording,
  type Analysis,
} from './acoustics';
describe('observational acoustic presentation', () => {
  it('never treats silence or three tones as arming evidence', () => {
    expect(audioGuidance(null)).toContain('does not prove arming');
    const analysis = {
      beeps: [{ long: false }, { long: false }, { long: false }],
      repeating_unit: null,
      trend: 'none',
    } as Analysis;
    expect(audioGuidance(analysis)).toContain('not confirmed for WANGCL');
  });
  it('sorts acoustic and operator events on one timeline and bounds waveform drawing', () => {
    const recording = {
      events: [{ offset_ms: 20, kind: 'operator', description: 'Power marked' }],
      analysis: {
        beeps: [
          {
            start_ms: 10,
            duration_ms: 100,
            frequency_hz: 1000,
            silence_before_ms: 10,
            long: false,
          },
        ],
      },
    } as Recording;
    expect(commonTimeline(recording).map((e) => e.offset_ms)).toEqual([10, 20]);
    expect(waveformPoints([-2, 0, 2])).toBe('0,76 400,40 800,4');
  });
  it('stores HRB label specifications without measured readings or inferred health', () => {
    expect(hrbBattery()).toEqual({
      manufacturer: 'HRB',
      chemistry: 'LiPo',
      cells: 3,
      nominal_v: 11.1,
      full_v: 12.6,
      capacity_mah: 6000,
      advertised_c: 50,
    });
    expect(hrbBattery()).not.toHaveProperty('measured_voltage');
  });
});
