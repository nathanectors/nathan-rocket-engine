// Display geometry only. No IPC, actuator mapping or persistent calibration.
type Sample = { t: number; a: number[]; spin: number; h: number | null };
const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / v.length;
const dot = (a: number[], b: number[]) => a.reduce((n, x, i) => n + x * b[i], 0);
const unit = (a: number[]) => a.map((x) => x / Math.hypot(...a));
const heights = (points: Sample[]) => points.flatMap((p) => (p.h === null ? [] : [p.h]));

export function append(points: Sample[], sample: Sample) {
  const last = points.at(-1);
  if (last && last.t === sample.t) return points;
  if (last && (last.t > sample.t || sample.t - last.t > 1500)) return [sample];
  return [...points, sample].filter((p) => sample.t - p.t <= 5500).slice(-32);
}

export function reference(sample: Sample) {
  const length = Math.hypot(...sample.a);
  if (!Number.isFinite(length) || length === 0) return null;
  return { up: unit(sample.a), height: sample.h };
}

export function pose(points: Sample[], base: ReturnType<typeof reference>) {
  const current = points.at(-1);
  if (!current || !base) return null;
  const load = Math.hypot(...current.a);
  const stable = Math.abs(load - 1) < 0.12 && current.spin < 25;
  const hasDirection = load > 0 && Number.isFinite(load);
  const axis = unit(Math.abs(base.up[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]);
  const right = unit(axis.map((v, i) => v - dot(axis, base.up) * base.up[i]));
  const [x, y, z] = base.up,
    [i, j, k] = right;
  const forward = [y * k - z * j, z * i - x * k, x * j - y * i];
  const vertical = dot(base.up, current.a);
  const angle = (v: number) => (Math.atan2(v, vertical) * 180) / Math.PI;
  const tilt = hasDirection
    ? (Math.acos(Math.max(-1, Math.min(1, vertical / load))) * 180) / Math.PI
    : null;
  const last = points.slice(-3);
  const h = heights(last);
  const height = base.height !== null && h.length === last.length ? mean(h) - base.height : null;
  const recent = points.slice(-12);
  let trend = 'Trend uncertain';
  if (height !== null && recent.length === 12 && heights(recent).length === 12) {
    const avg = (start: number) => mean(heights(recent.slice(start, start + 4)));
    const delta = avg(8) - avg(0);
    const rate = (start: number) =>
      ((avg(start + 4) - avg(start)) * 1000) / (recent[start + 4].t - recent[start].t);
    const previous = rate(0),
      latest = rate(4);
    const change = Math.abs(latest) - Math.abs(previous);
    trend = Math.abs(delta) < 1.5 ? 'No clear height change' : delta > 0 ? 'Rising' : 'Descending';
    if (Math.abs(delta) >= 1.5 && previous * latest > 0 && Math.abs(change) > 0.8)
      trend += change > 0 ? ' · speeding up' : ' · slowing down';
  }
  return {
    tilt,
    stable,
    front: hasDirection ? angle(dot(right, current.a)) : 0,
    side: hasDirection ? angle(dot(forward, current.a)) : 0,
    height,
    trend,
    load,
  };
}
