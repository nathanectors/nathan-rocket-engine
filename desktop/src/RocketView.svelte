<script lang="ts">
  import { append, reference, pose } from './rocketView';
  export let motion:
    | null
    | undefined
    | {
        timestamp_ms: number;
        acceleration_g: number[];
        angular_velocity_dps: number[];
      };
  export let starting: boolean;
  export let altitude: number | null;
  let points: Parameters<typeof append>[0] = [];
  let base: ReturnType<typeof reference> = null;
  function sample(m: typeof motion, h: number | null) {
    if (!m) {
      points = [];
      base = null;
      return;
    }
    const next = append(points, {
      t: m.timestamp_ms,
      a: m.acceleration_g,
      spin: Math.hypot(...m.angular_velocity_dps),
      h,
    });
    if (!base || (next !== points && next.length === 1)) base = reference(next[0]);
    if (base && base.height === null && h !== null) base = { ...base, height: h };
    points = next;
  }
  $: sample(motion, altitude);

  $: view = pose(points, base);
  // Decorative animation frames only. The tilt magnitude selects the scene,
  // with no relationship between the artwork and physical motor positions.
  function animationFrame(degrees: number | null | undefined) {
    if (degrees == null) return null;
    const blend = Math.min(1, Math.max(0, (degrees - 3) / 25));
    return [74, 34, 16, 56].map((keyframe) => Math.round(45 + (keyframe - 45) * blend));
  }
  $: scene = starting && !view ? [45, 45, 45, 45] : animationFrame(view?.tilt);
  $: lift = Math.max(-20, Math.min(38, (view?.height ?? 0) * 4));
</script>

<section aria-label="Rocket visualization">
  <div class="heading">
    <strong>Rocket · bench view</strong><span>Simulation only · no motor output</span>
  </div>
  {#if !view}<p>
      {starting
        ? 'Animation started · waiting for the first sensor reading…'
        : motion
          ? 'Waiting for a usable acceleration vector…'
          : 'Position the rocket upright at ground level, then press Start.'}
    </p>{/if}
  {#if view}
    <div class="readout">
      <strong
        >{view.tilt === null ? 'Tilt uncertain' : view.tilt < 3 ? 'Upright' : 'Tilted'}
        {view.tilt === null ? '' : view.tilt.toFixed(1) + '°'}</strong
      >
      {#if !view.stable}<span>Motion may distort tilt</span>{/if}
      <span>Load {view.load.toFixed(2)} g</span>
      <span
        >{view.height === null
          ? 'Height unavailable'
          : (view.height > 0 ? '+' : '') + view.height.toFixed(1) + ' m from start'}</span
      >
      {#if view.height !== null}<span>{view.trend}</span>{#if Math.abs(view.height) < 1.5}<span
            >Near starting height</span
          >{/if}{/if}
    </div>
    {#if base?.height === null}<p>
        The first available pressure reading will set zero height.
      </p>{/if}
  {/if}
  <div class="stage">
    <svg
      viewBox="0 0 400 264"
      role="img"
      aria-label="Two perpendicular views of apparent tilt and relative height"
    >
      <defs>
        <linearGradient id="hull"
          ><stop stop-color="#7797b1" /><stop offset=".4" stop-color="white" /><stop
            offset="1"
            stop-color="#86a2be"
          /></linearGradient
        >
        <linearGradient id="jet" x2="0" y2="1"
          ><stop stop-color="#fff4bf" /><stop
            offset="1"
            stop-color="#ff8139"
            stop-opacity="0"
          /></linearGradient
        >
        <pattern id="grid" width="20" height="20" patternUnits="userSpaceOnUse"
          ><path d="M20 0H0V20" fill="none" stroke="#21364b" /></pattern
        >
      </defs>
      <rect width="400" height="264" fill="url(#grid)" />
      {#each [view?.front ?? 0, view?.side ?? 0] as angle, index}
        <g transform={`translate(${100 + 200 * index} 0)`}>
          <path d="M0 32V238 M-80 195H80" stroke="#5da8b6" stroke-dasharray="4 5" />
          <text y="23" fill="#b4d5df" text-anchor="middle"
            >{index ? 'SIDE' : 'FRONT'} · {view && scene ? angle.toFixed(1) + '°' : '—'}</text
          >
          {#if scene || !view}
            <g class="ship" style:transform={`translateY(${137 - lift}px) rotate(${angle}deg)`}>
              {#each scene ?? [0, 0, 0, 0] as power, n}
                <g transform={`translate(${n * 10 - 15} 49)`}>
                  <path d="M-3 0H3L5 9H-5Z" fill="#72899d" />
                  <path
                    d="M-5 9H5Q6 18 0 37Q-6 18 -5 9"
                    class="plume"
                    fill="url(#jet)"
                    style:transform={`scaleY(${power / 45})`}
                    style:transform-origin="0px 9px"
                  />
                </g>
              {/each}
              <path d="M-15 10L-31 37V53L0 40L31 53V37L15 10" fill="#ec7047" />
              <path d="M0 -72Q-18 -53 -18 -23V49H18V-23Q18 -53 0 -72" fill="url(#hull)" />
              <path d="M0 -72Q-10 -61 -14 -46H14Q10 -61 0 -72M-18 28H18V36H-18Z" fill="#ee734d" />
              <circle cy="-20" r="9" stroke="#58738e" stroke-width="3" fill="#112f49" />
              <circle cx="-2" cy="-23" r="3" fill="#74e2eb" />
            </g>
          {:else}
            <text y="135" text-anchor="middle" fill="#f5bb70">Motion uncertain</text>
          {/if}
        </g>
      {/each}
    </svg>
    <div class="bars">
      <strong>Illustrative power</strong>
      {#each [0, 1, 2, 3] as n}
        <div>Engine {n + 1} <b>{scene ? scene[n] + '%' : '—'}</b></div>
        <div class="track"><div style:width={(scene?.[n] ?? 0) + '%'}></div></div>
      {/each}
    </div>
  </div>
  <p>
    Engine bars show an imagined correction and balance again as you straighten the sensor. Tilt
    assumes gentle movement. Pressure trends cannot confirm ground clearance or landing.
  </p>
</section>

<style>
  section {
    padding: 16px;
    border: 1px solid #375268;
    border-radius: 14px;
    background: #101e2e;
    color: #dcebf5;
    margin: 16px 0;
  }
  .heading,
  .readout {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 18px;
  }
  .heading {
    justify-content: space-between;
  }
  .heading span,
  .readout strong,
  b {
    color: #79e3ce;
  }
  p,
  span {
    font-size: 0.9rem;
  }
  .readout {
    margin: 16px 0;
    font-variant-numeric: tabular-nums;
  }
  .stage {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    background: #091422;
    border-radius: 10px;
    overflow: hidden;
  }
  svg {
    flex: 2 1 300px;
    min-width: 0;
    max-height: 345px;
    font: 12px monospace;
  }
  .bars {
    padding: 20px;
    flex: 1 1 156px;
    font-size: 0.9rem;
  }
  .bars strong {
    display: block;
    margin-bottom: 16px;
  }
  b {
    float: right;
  }
  .track {
    background: #263a4e;
    border-radius: 6px;
    margin: 6px 0 14px;
    overflow: hidden;
  }
  .track div {
    background: linear-gradient(90deg, #4088c8, #75e2cf);
    height: 8px;
  }
  @keyframes shimmer {
    from {
      opacity: 0.62;
    }
    to {
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: no-preference) {
    .plume {
      animation: shimmer 0.28s ease-in-out infinite alternate;
    }
    .ship,
    .ship path {
      transition: transform 0.38s ease-out;
    }
    .track div {
      transition: width 0.38s;
    }
  }
</style>
