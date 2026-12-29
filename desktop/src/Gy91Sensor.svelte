<script lang="ts">
  import RocketView from './RocketView.svelte';
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import type { View } from './models';
  export let rocket = false;
  export let device: View['device'] | undefined;
  export let onRefresh: () => Promise<void>;
  let batteryDisconnected = false;
  let pending = false;
  let error = '';
  let root: HTMLElement;
  let seenAt = 0;
  let clock = Date.now();
  let lastStamp: number | undefined;
  let connectionId: number | undefined;
  type Motion = NonNullable<NonNullable<View['device']['gy91']>['motion']>;
  let history: Motion[] = [];
  const axes = ['X', 'Y', 'Z'];
  const colours = ['#e47b65', '#72c6a2', '#80b4ff'];
  $: supported = !!device?.device?.features.includes('gy91-probe-gpio21-22-v1');
  $: report = device?.gy91;
  $: motion = report?.motion;
  $: environment = report?.environment;
  const directions = ['N', 'NE', 'E', 'SE', 'S', 'SW', 'W', 'NW'];
  $: blocked =
    !supported ||
    !device?.connected ||
    device.simulated ||
    device.telemetry?.state !== 'Disarmed' ||
    !!device.telemetry?.signal ||
    !!device.pwm_test?.active ||
    !!device.experiment.active ||
    !!report?.active ||
    !!report?.listening;
  $: if (connectionId !== device?.connection_id) {
    connectionId = device?.connection_id;
    history = [];
    lastStamp = undefined;
    seenAt = 0;
  }
  $: if (motion && motion.timestamp_ms !== lastStamp) {
    lastStamp = motion.timestamp_ms;
    seenAt = Date.now();
    history = [...history, motion].slice(-100);
  }
  $: fresh = !!device?.connected && !!report?.listening && !!motion && clock - seenAt < 1500;
  const hex = (value: number) => `0x${value.toString(16).padStart(2, '0').toUpperCase()}`;
  function line(key: 'acceleration_g' | 'angular_velocity_dps', axis: number, range: number) {
    if (!history.length) return '';
    const first = history[0].timestamp_ms;
    const duration = Math.max(10000, history[history.length - 1].timestamp_ms - first);
    return history
      .map(
        (s, i) =>
          `${i ? 'L' : 'M'}${10 + ((s.timestamp_ms - first) / duration) * 580},${75 - (Math.max(-range, Math.min(range, s[key][axis])) / range) * 60}`,
      )
      .join(' ');
  }
  async function run(live: boolean) {
    pending = true;
    error = '';
    history = [];
    lastStamp = motion?.timestamp_ms;
    seenAt = 0;
    try {
      if (live) await invoke('gy91_listen', { enabled: true, batteryDisconnected });
      else await invoke('gy91_probe', { batteryDisconnected });
      await onRefresh();
    } catch (e) {
      error = String(e);
    } finally {
      pending = false;
    }
  }
  async function stop() {
    try {
      await invoke('gy91_listen', { enabled: false, batteryDisconnected: false });
      await onRefresh();
    } catch (e) {
      error = String(e);
    }
  }
  onMount(() => {
    const timer = window.setInterval(() => {
      clock = Date.now();
    }, 250);
    const stopIfRunning = () => {
      if (pending || report?.active || report?.listening) void stop();
    };
    const visibility = () => {
      if (document.hidden) stopIfRunning();
    };
    const details: HTMLDetailsElement[] = [];
    for (let node = root.parentElement; node; node = node.parentElement) {
      if (node instanceof HTMLDetailsElement) details.push(node);
    }
    const toggle = () => {
      if (details.some((d) => !d.open)) stopIfRunning();
    };
    details.forEach((d) => d.addEventListener('toggle', toggle));
    document.addEventListener('visibilitychange', visibility);
    window.addEventListener('pagehide', stopIfRunning);
    return () => {
      window.clearInterval(timer);
      details.forEach((d) => d.removeEventListener('toggle', toggle));
      document.removeEventListener('visibilitychange', visibility);
      window.removeEventListener('pagehide', stopIfRunning);
      stopIfRunning();
    };
  });
</script>

<section bind:this={root}>
  {#if !rocket}<h2>GY-91 motion sensor</h2>
    <p>
      Move or tilt the sensor by hand to see acceleration and rotation rate. SDA → GPIO21, SCL →
      GPIO22. Keep the ESC battery disconnected and control disarmed with signal OFF.
    </p>
    <p>Connect 3V3 and GND, and tie NCS and CSB to 3V3 for I²C. Leave VIN unconnected.</p>{:else}<p>
      Keep control disarmed and the ESC battery disconnected. Signal must be OFF.
    </p>{/if}
  {#if device?.connected && !supported}<p class="hint">
      Install the sensor firmware using Setup first. Simulation supplies no sensor measurements.
    </p>{/if}
  <label class="check"
    ><input type="checkbox" bind:checked={batteryDisconnected} />ESC battery is physically
    disconnected</label
  >
  <div class="actions">
    {#if !rocket}<button
        class="secondary"
        disabled={blocked || pending || !batteryDisconnected}
        onclick={() => run(false)}>Check sensor</button
      >{/if}
    {#if report?.listening || report?.active}
      <button class="secondary" disabled={!device?.connected} onclick={stop}>Stop readings</button>
    {:else}
      <button
        class="primary"
        disabled={blocked || pending || !batteryDisconnected}
        onclick={() => run(true)}>{rocket ? 'Start' : 'Start readings'}</button
      >
    {/if}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if rocket}
    {#key connectionId}
      <RocketView
        starting={pending || (!!report?.listening && !motion)}
        motion={fresh && device?.telemetry?.state === 'Disarmed' && !device.telemetry.signal
          ? motion
          : null}
        altitude={environment?.pressure_altitude_m ?? null}
      />
    {/key}
  {/if}
  {#if report}
    <p aria-live="polite">
      {report.active
        ? 'Checking sensor…'
        : fresh
          ? 'Live readings'
          : report.listening
            ? 'Waiting for fresh readings…'
            : 'Stopped · historical results'}
    </p>
    <p>{report.message}</p>
  {/if}
  {#if report?.results.length}
    <h3>Chip identification results</h3>
    <ul>
      {#each report.results as chip}
        <li>
          {chip.register === 0x75 ? 'Motion' : 'Pressure'} address {hex(chip.address)}:
          {chip.chip_id === null
            ? `No reply (${chip.error || 'unavailable'})`
            : `ID ${hex(chip.chip_id)} · ${chip.recognized ? 'recognized' : 'unsupported'}`}
        </li>
      {/each}
    </ul>
  {/if}
  {#if motion}
    <p class="hint">
      {fresh ? 'Latest sample' : 'Historical sample · not live'} · device uptime {motion.timestamp_ms}
      ms · die temperature {motion.die_temperature_c.toFixed(1)} °C
    </p>
    {#if environment}
      <h3>Atmosphere and compass {fresh ? '' : '· historical'}</h3>
      <table>
        <tbody>
          <tr
            ><th>Atmospheric pressure</th><td
              >{environment.pressure_hpa == null
                ? 'BMP280 unavailable'
                : environment.pressure_hpa.toFixed(2) + ' hPa'}</td
            ></tr
          >
          <tr
            ><th>Estimated pressure altitude</th><td
              >{environment.pressure_altitude_m == null
                ? 'Unavailable'
                : environment.pressure_altitude_m.toFixed(1) + ' m'}</td
            ></tr
          >
          <tr
            ><th>Magnetic heading (+X)</th><td>
              {#if environment.heading_deg != null}
                {Math.round(environment.heading_deg) % 360}° {directions[
                  Math.round(environment.heading_deg / 45) % 8
                ]}
              {:else if environment.magnetic_ut}
                Hold level, +Z up, away from magnets
              {:else}
                {environment.compass_status ??
                  'AK8963 unavailable · update firmware for diagnostics'}
              {/if}
            </td></tr
          >
          {#if environment.magnetic_ut}
            <tr
              ><th>Magnetic field X / Y / Z</th><td
                >{environment.magnetic_ut.map((v) => v.toFixed(1)).join(' / ')} µT</td
              ></tr
            >
          {/if}
        </tbody>
      </table>
      <p class="hint">
        Altitude uses 1013.25 hPa at sea level and varies with weather. Heading is uncalibrated and
        relative to magnetic north. Keep clear of the motor and metal.
      </p>
    {:else if fresh}
      <p class="hint">
        Waiting for pressure and compass data. Older firmware requires an update through Setup.
      </p>
    {/if}
    {#if !rocket}<table>
        <caption>Uncalibrated motion · sensor axes · gravity included</caption>
        <thead><tr><th>Axis</th><th>Acceleration (g)</th><th>Rotation rate (°/s)</th></tr></thead>
        <tbody
          >{#each axes as axis, i}<tr
              ><th style:color={colours[i]}>{axis}</th><td>{motion.acceleration_g[i].toFixed(3)}</td
              ><td>{motion.angular_velocity_dps[i].toFixed(2)}</td></tr
            >{/each}</tbody
        >
      </table>
      {#each [{ key: 'acceleration_g' as const, title: 'Acceleration', range: 2, unit: 'g' }, { key: 'angular_velocity_dps' as const, title: 'Rotation rate', range: 250, unit: '°/s' }] as metric}
        <figure>
          <figcaption>
            {metric.title} · ±{metric.range}
            {metric.unit} · X red / Y green / Z blue · recent samples
          </figcaption>
          <svg
            viewBox="0 0 600 150"
            role="img"
            aria-label={`${metric.title} over time for X, Y and Z axes`}
          >
            <path d="M10 15H590 M10 75H590 M10 135H590" stroke="currentColor" opacity="0.18" />
            {#each axes as _, i}<path
                d={line(metric.key, i, metric.range)}
                fill="none"
                stroke={colours[i]}
                stroke-width="2"
              />{/each}
            {#if history.length}
              {@const latest = history[history.length - 1]}
              {@const first = history[0].timestamp_ms}
              {@const duration = Math.max(10000, latest.timestamp_ms - first)}
              {#each axes as _, i}
                <circle
                  cx={10 + ((latest.timestamp_ms - first) / duration) * 580}
                  cy={75 -
                    (Math.max(-metric.range, Math.min(metric.range, latest[metric.key][i])) /
                      metric.range) *
                      60}
                  r="3"
                  fill={colours[i]}
                />
              {/each}
            {/if}
          </svg>
        </figure>
      {/each}
      <p class="hint">
        At rest, acceleration magnitude is about 1 g because it includes gravity; rotation rate
        should be near zero. No position, speed or attitude is inferred. Range: ±2 g / ±250 °/s.
      </p>{/if}
  {:else}<p>No motion readings yet.</p>{/if}
  <p class="hint">
    Chip detection alone does not verify measurements. Sensor observations never authorize or
    command the motor.
  </p>
</section>

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem;
    margin-block: 1rem;
  }
  table {
    width: 100%;
    text-align: left;
    font-variant-numeric: tabular-nums;
  }
  th,
  td {
    padding: 0.5rem;
  }
  caption {
    text-align: left;
    padding-block: 0.5rem;
  }
  figure {
    margin: 1rem 0;
  }
  svg {
    display: block;
    width: 100%;
    max-height: 180px;
  }
  figcaption {
    font-size: 0.85rem;
  }
</style>
