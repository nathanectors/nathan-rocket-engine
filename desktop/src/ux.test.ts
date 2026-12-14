import { audioGuidance, type Analysis } from './acoustics';
import { describe, it, expect } from 'vitest';
import {
  compatiblePorts,
  friendlyError,
  newReview,
  operatingStatus,
  stepDescription,
  retainEvidence,
  observationGuidance,
} from './ux';
import { defaultConfig, type Telemetry } from './models';
describe('beginner workflow presentation', () => {
  it('hides unrelated and duplicate macOS ports by default', () => {
    const ports = [
      { name: '/dev/cu.esp', label: 'ESP32', likely_esp32: true },
      { name: '/dev/tty.esp', label: 'ESP32', likely_esp32: true },
      { name: '/dev/cu.Bluetooth', label: 'Bluetooth', likely_esp32: false },
    ];
    expect(compatiblePorts(ports)).toHaveLength(1);
    expect(compatiblePorts(ports, true)).toHaveLength(2);
  });
  it('explains firmware mismatch and disconnected safety without state-machine jargon', () => {
    expect(friendlyError('Protocol mismatch: 99')).toContain('Setup');
    expect(friendlyError('Serial timeout')).toContain('Control will stay disabled');
  });
  it('does not describe commanded stop as a physical stop', () => {
    expect(operatingStatus({ state: 'Disarmed', config: defaultConfig } as Telemetry, true)).toBe(
      'Control disabled',
    );
    expect(operatingStatus({ state: 'EmergencyStop' } as Telemetry, true)).toContain(
      'STOP requested',
    );
    expect(operatingStatus(null, false)).toBe('Controller disconnected');
  });
  it('starts with unverified evidence and readable procedure descriptions', () => {
    expect(newReview().signal_verified).toBe(false);
    expect(newReview().outcome).toBe('inconclusive');
    expect(stepDescription({ type: 'wait', ms: 3000 })).toContain('does not confirm arming');
    expect(stepDescription({ type: 'stop' })).toContain('end the procedure');
  });
  it('preserves unrelated verification and never treats twitching as low throttle', () => {
    const review = {
      ...newReview(),
      signal_verified: true,
      stop_verified: true,
      arming_verified: true,
    };
    const next = { ...defaultConfig, arming_duration_ms: 4000 };
    expect(retainEvidence(defaultConfig, next, review)).toMatchObject({
      signal_verified: true,
      stop_verified: true,
      arming_verified: false,
    });
    expect(observationGuidance('twitching')).toContain('does not justify increasing throttle');
  });
  it('distinguishes rejected serial data from a missing controller', () => {
    const message = friendlyError('Serial framing error: 21 rejected frames; STOP requested');
    expect(message).toContain('received but rejected');
    expect(message).not.toContain('check the USB cable');
    expect(friendlyError('Serial acknowledgement/telemetry timeout')).toContain(
      'stopped responding',
    );
  });
});

it('distinguishes rotation candidates from continuous stationary tones even when tones were segmented', () => {
  const analysis = {
    beeps: [{ duration_ms: 3000 }],
    behaviour: { category: 'possible_sustained_rotation' },
  } as Analysis;
  expect(audioGuidance(analysis)).toContain('sustained rotation');
  expect(audioGuidance(analysis)).toContain('never raises throttle');
  analysis.behaviour!.category = 'sustained_tonal_activity';
  expect(audioGuidance(analysis)).toContain('rotation remains unconfirmed');
});
