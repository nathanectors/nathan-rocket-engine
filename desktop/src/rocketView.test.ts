import { expect, it } from 'vitest';
import { append, reference, pose } from './rocketView';
const sample = (index: number, h: number | null = 80, a = [1, 0, 0]) => ({
  t: index * 400,
  a,
  h,
  spin: 0,
});
const still = Array.from({ length: 6 }, (_, i) => sample(i));
it('starts on a single reading even with motion and no pressure', () => {
  const base = reference(still[0]);
  expect(base?.height).toBe(80);
  const first = { ...sample(0, null, [0, 0, 1.18]), spin: 35 };
  expect(pose([first], reference(first))).toMatchObject({ tilt: 0, stable: false, height: null });
  expect(reference(sample(0, 80, [0, 0, 0]))).toBeNull();
  expect(pose(still, base)?.tilt).toBe(0);
  expect(pose([...still, sample(6, null, [0, 1, 0])], base)).toMatchObject({
    height: null,
    tilt: 90,
  });
  expect(pose([...still, sample(6, 80, [2, 0, 0])], base)?.stable).toBe(false);
  expect(reference(sample(0, null))?.height).toBeNull();
});
it('ignores duplicates and starts over on clock discontinuities', () => {
  expect(append(still, sample(5))).toBe(still);
  expect(append(still, sample(0))).toHaveLength(1);
  expect(append(still, sample(12))).toHaveLength(1);
});
it('reports barometric trends only across a complete window', () => {
  const window = (groups: number[]) =>
    groups.flatMap((h, i) => Array.from({ length: 4 }, (_, j) => sample(i * 4 + j, h)));
  const base = reference(still[0]);
  expect(pose(window([80, 82, 87]), base)?.trend).toBe('Rising · speeding up');
  expect(pose(window([90, 83, 81]), base)?.trend).toBe('Descending · slowing down');
  expect(pose(window([80, 80.1, 79.9]), base)?.trend).toBe('No clear height change');
  expect(pose([...window([80, 83, 86]), sample(12, null)], base)?.trend).toBe('Trend uncertain');
});
