<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    defaultConfig,
    waveform,
    plot,
    filteredLogs,
    utc,
    type View,
    type Port,
    type Config,
    type Profile,
    type Experiment,
  } from './models';
  import './style.css';
  let view: View | null = null,
    ports: Port[] = [],
    page = 'Laboratory',
    target = 'simulator',
    theme = localStorage.getItem('theme') || 'dark';
  let error = '',
    notice = '',
    form: Config = { ...defaultConfig },
    pulse = 1010,
    commandLine = '',
    filter = '',
    onlyErrors = false,
    expectedVersion = '0.2.0',
    image: string | null = null;
  let selectedGuide = 0,
    designer = '',
    profileText = '',
    profileName = 'WANGCL 40A — experimental',
    actual = '',
    beeps = '',
    health: { name: string; ready: boolean; detail: string; remediation: string }[] = [];
  let confirmation: {
      title: string;
      body: string;
      action: () => Promise<void>;
      physical: boolean;
    } | null = null,
    consent = false,
    batterySafe = false;
  let loaded = false,
    lastError = '',
    polling = false;
  const pages = [
    'Laboratory',
    'Devices',
    'Firmware',
    'Experiments',
    'Designer',
    'Profiles',
    'Logs',
  ];
  $: telemetry = view?.device.telemetry;
  $: connected = !!view?.device.connected;
  $: simulation = !!view?.device.simulated;
  $: config = telemetry?.config || defaultConfig;
  $: guide = view?.templates[selectedGuide];
  $: entries = filteredLogs(view?.device.history || [], filter, onlyErrors);
  $: samples = (view?.device.history || [])
    .filter((l) => l.response)
    .map((l) => l.response!.telemetry)
    .slice(-100);
  $: historyPlot = plot(
    samples.map((t) => t.pulse_us),
    500,
    2500,
  );
  $: frequencyPlot = plot(
    samples.map((t) => t.config.frequency),
    0,
    400,
  );
  $: dutyPlot = plot(
    samples.map((t) => t.duty_percent),
    0,
    100,
  );
  $: stateNames = [
    'Boot',
    'Disarmed',
    'Arming',
    'Ready',
    'Running',
    'Calibrating',
    'Fault',
    'EmergencyStop',
  ];
  $: statePlot = plot(
    samples.map((t) => stateNames.indexOf(t.state)),
    0,
    7,
  );
  function mountDialog(node: HTMLDialogElement) {
    node.showModal();
    return {
      destroy() {
        node.close();
      },
    };
  }
  function emergencyKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      confirmation = null;
      if (connected) void stop();
    }
  }
  async function call<T = void>(name: string, args: Record<string, unknown> = {}): Promise<T> {
    try {
      return await invoke<T>(name, args);
    } catch (e) {
      error = String(e);
      throw e;
    }
  }
  async function refresh() {
    if (polling) return;
    polling = true;
    try {
      const next = await invoke<View>('snapshot');
      view = next;
      if (!loaded) {
        form = { ...(next.device.telemetry?.config || defaultConfig) };
        designer = JSON.stringify(next.templates[0], null, 2);
        profileText = JSON.stringify(next.profiles[0], null, 2);
        loaded = true;
      }
      if (next.device.error && next.device.error !== lastError) {
        lastError = next.device.error;
        error = lastError;
      }
    } catch (e) {
      error = `Desktop backend unavailable. Launch with cargo xtask dev. ${e}`;
    } finally {
      polling = false;
    }
  }
  async function scan() {
    ports = await call<Port[]>('ports');
  }
  onMount(() => {
    void refresh();
    void scan().catch(() => {});
    const poll = setInterval(() => void refresh(), 400);
    const scanTimer = setInterval(() => void scan().catch(() => {}), 5000);
    const visibility = () => {
      if (document.hidden && connected) void invoke('emergency_stop').catch(() => {});
    };
    document.addEventListener('visibilitychange', visibility);
    return () => {
      clearInterval(poll);
      clearInterval(scanTimer);
      document.removeEventListener('visibilitychange', visibility);
    };
  });
  function ask(title: string, body: string, action: () => Promise<void>, physical = false) {
    consent = false;
    batterySafe = false;
    confirmation = { title, body, action, physical };
  }
  async function accept() {
    if (!confirmation || !consent || (confirmation.physical && !batterySafe)) return;
    const action = confirmation.action;
    confirmation = null;
    try {
      await action();
      await refresh();
    } catch {
      /* call() displays the error */
    }
  }
  async function connect() {
    const action = async () => {
      await call('connect', { target, authorized: true });
      notice = 'Connecting and performing protocol handshake…';
    };
    if (target.startsWith('simulator')) await action();
    else
      ask(
        'Connect physical ESP32',
        'Opening the serial port can reset the board. Secure the unloaded motor, remove the propeller, and disconnect ESC battery power.',
        action,
        true,
      );
  }
  async function esc(type: string, args?: unknown, authorize = false) {
    const command = { type: 'esc', args: args === undefined ? { type } : { type, args } };
    const action = async () => {
      await call('operation', { command, authorized: true });
    };
    if (authorize)
      ask(
        'Authorize ESC command',
        `${type.toUpperCase()} ${args === undefined ? '' : JSON.stringify(args)}. Commanded values are hypotheses. Confirm the bench is safe for possible movement and the physical battery disconnect is accessible.`,
        action,
      );
    else await call('operation', { command, authorized: false });
  }
  async function stop() {
    try {
      await call('emergency_stop');
      notice = 'STOP requested. Disconnect battery independently if there is unexpected motion.';
    } catch {}
    await refresh();
  }
  function apply() {
    ask(
      'Apply runtime configuration',
      'This selects the startup profile. Any extension beyond the conservative restricted range needs your explicit acceptance here. Device must be Disarmed with signal OFF. Arming pulse can cause motion.',
      async () => {
        await call('operation', {
          command: { type: 'configure', args: { config: form, confirm_extended_range: true } },
          authorized: true,
        });
      },
    );
  }
  function job(action: string) {
    const run = async () => {
      await call('firmware_job', {
        request: {
          action,
          port: target,
          authorized: true,
          physically_safe: true,
          image,
          expected_version: expectedVersion,
        },
      });
    };
    if (['build', 'clean'].includes(action)) {
      void run().catch(() => {});
    } else
      ask(
        action === 'reset' ? 'Reset physical board' : 'Authorize firmware deployment',
        `Port: ${target}. Expected firmware: ${expectedVersion}. This workflow stops/disarms a connected device, releases serial, ${action === 'build_flash' ? 'builds and ' : ''}${action === 'reset' ? 'resets' : 'flashes'} the selected original ESP32, then reconnects and verifies its protocol/version. No automatic arming.`,
        run,
        true,
      );
  }
  async function chooseImage() {
    image = await call<string | null>('choose_image');
  }
  async function startExperiment(experiment: Experiment) {
    ask(
      'Preview & authorize experiment',
      `${experiment.name}\n\n${experiment.objective}\n\nPreconditions:\n${experiment.preconditions.join('\n')}\n\nComplete procedure:\n${JSON.stringify(experiment.steps, null, 2)}\n\nExpected: ${experiment.expected}\n\nThis may apply PWM and move the motor. Physical arming and calibration still require separate confirmations.`,
      async () => {
        await call('start_experiment', { experiment, authorized: true });
      },
    );
  }
  async function resume() {
    if (view?.device.experiment.confirm_armed || view?.device.experiment.calibration)
      ask(
        view.device.experiment.calibration
          ? 'Authorize throttle calibration'
          : 'Confirm physically observed arming',
        view.device.experiment.waiting || '',
        async () => {
          await call('resume_experiment', { actual, beeps, authorized: true });
          actual = '';
          beeps = '';
        },
      );
    else {
      await call('resume_experiment', { actual, beeps, authorized: false });
      actual = '';
      beeps = '';
    }
  }
  async function saveDesigner() {
    try {
      const experiment = JSON.parse(designer);
      await call('validate_experiment', { experiment });
      await call('save_experiment', { experiment });
      notice = 'Experiment saved as a new local revision.';
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }
  async function runDesigner() {
    try {
      const e = JSON.parse(designer);
      await call('validate_experiment', { experiment: e });
      await startExperiment(e);
    } catch (e) {
      error = String(e);
    }
  }
  async function saveProfile() {
    try {
      const profile = JSON.parse(profileText) as Profile;
      await call('save_profile', { profile });
      notice = 'Profile saved as a new revision; previous evidence retained.';
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }
  function useProfile(p: Profile) {
    form = { ...p.config };
    profileName = p.name;
    page = 'Laboratory';
    notice = 'Profile loaded into editor. Apply explicitly; nothing was sent to the device.';
  }
  async function exportLogs(csv = false) {
    const text = await call<string>('export_logs', { csv });
    download(
      csv ? 'laboratory.csv' : 'laboratory.json',
      text,
      csv ? 'text/csv' : 'application/json',
    );
  }
  function download(name: string, text: string, type = 'application/json') {
    const url = URL.createObjectURL(new Blob([text], { type }));
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.click();
    URL.revokeObjectURL(url);
  }
  async function importText(event: Event, kind: 'profile' | 'experiment') {
    const file = (event.target as HTMLInputElement).files?.[0];
    if (!file) return;
    const text = await file.text();
    if (kind === 'profile') {
      profileText = text;
    } else designer = text;
    notice = 'Imported into editor. Validate and save before use.';
  }
  function toggleTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
    localStorage.setItem('theme', theme);
  }
  async function consoleSend() {
    ask(
      'Review serial command',
      `${commandLine}\nEvery movement, physical arming confirmation, range confirmation and calibration confirmation requires deliberate operator approval. STOP remains immediately available.`,
      async () => {
        await call('console', { line: commandLine, authorized: true });
        commandLine = '';
      },
    );
  }
</script>

<svelte:window onkeydown={emergencyKey} />
<div class="app" data-theme={theme}>
  <aside class="sidebar">
    <div class="brand">
      <div class="brand-icon">N<span>↗</span></div>
      <div>NATHAN<span>ENGINEERING LABORATORY</span></div>
    </div>
    <div class="workspace-label">WORKSPACE <span>V0.2</span></div>
    <nav aria-label="Main navigation">
      {#each pages as item, i}<button class:active={page === item} onclick={() => (page = item)}
          ><span class="nav-icon">{['⌁', '▣', '↥', '⊞', '⌘', '▤', '≡'][i]}</span
          >{item}{#if item === 'Devices'}<span class="nav-count">{ports.length}</span>{/if}</button
        >{/each}
    </nav>
    <div class="sidebar-bottom">
      <div class="hardware-outline">◇</div>
      <b>Original ESP32 · Xtensa</b>
      <p>USB serial / Hardware LEDC</p>
      <button
        class="subtle"
        onclick={async () => {
          health = await call('doctor');
          page = 'Devices';
        }}>Environment doctor ↗</button
      ><button class="subtle" onclick={toggleTheme}
        >◐ {theme === 'dark' ? 'Light' : 'Dark'} appearance</button
      >
    </div>
  </aside>
  <div class="workspace">
    <header>
      <div class="breadcrumb">Workspace <span>/</span> <b>{page}</b></div>
      <div class="header-actions">
        <span class="connection-dot" class:online={connected}></span><span
          >{connected
            ? simulation
              ? 'Simulator online'
              : 'Device connected'
            : 'No device connected'}</span
        ><button class="emergency" onclick={stop}>■ EMERGENCY STOP <kbd>Esc</kbd></button>
      </div>
    </header>
    <main>
      <div class="page-title">
        <div>
          <div class="eyebrow">ESC DEVELOPMENT & DIAGNOSTICS</div>
          <h1>
            {page === 'Laboratory'
              ? 'ESC laboratory'
              : page === 'Devices'
                ? 'Device management'
                : page === 'Firmware'
                  ? 'Firmware deployment'
                  : page === 'Experiments'
                    ? 'Guided experiments'
                    : page === 'Designer'
                      ? 'Experiment designer'
                      : page === 'Profiles'
                        ? 'ESC profiles'
                        : 'Logs & telemetry'}
          </h1>
          <p>
            {page === 'Laboratory'
              ? 'Configure, observe, and test with deliberate control.'
              : 'Nathan Rocket Engine Laboratory · original ESP32 bench workspace'}
          </p>
        </div>
        <span class="pill" class:sim={simulation}
          >{connected
            ? simulation
              ? 'SIMULATION · NO HARDWARE'
              : 'PHYSICAL DEVICE'
            : 'OFFLINE'}</span
        >
      </div>
      {#if error}<div class="banner error" role="alert">
          <span>{error}</span><button onclick={() => (error = '')} aria-label="Dismiss error"
            >×</button
          >
        </div>{/if}
      {#if notice}<div class="banner notice" role="status">
          <span>{notice}</span><button onclick={() => (notice = '')} aria-label="Dismiss notice"
            >×</button
          >
        </div>{/if}
      <div class="safety-strip">
        <span>△</span> Unloaded bench testing only. Secure motor · remove propeller · keep battery
        disconnect accessible. <b>Software STOP does not independently remove power.</b>
      </div>
      {#if page === 'Laboratory'}
        <div class="metrics">
          <article>
            <div class="metric-label">COMMANDED PULSE</div>
            <strong>{telemetry?.pulse_us ?? '—'} <small>µs</small></strong><span
              >Commanded, not measured</span
            >
          </article>
          <article>
            <div class="metric-label">PWM FREQUENCY</div>
            <strong>{telemetry?.config.frequency ?? '—'} <small>Hz</small></strong><span
              >Period {telemetry?.period_us.toFixed(1) ?? '—'} µs</span
            >
          </article>
          <article>
            <div class="metric-label">OUTPUT DUTY</div>
            <strong>{telemetry?.duty_percent.toFixed(3) ?? '—'} <small>%</small></strong><span
              >{telemetry?.duty_counts ?? 0} / 65,536 hardware ticks</span
            >
          </article>
          <article>
            <div class="metric-label">ESC STATE</div>
            <strong class="state-value">{telemetry?.state ?? 'Offline'}</strong><span
              >{telemetry?.signal ? 'Signal enabled' : 'Signal disabled'} · physical arming unmeasured</span
            >
          </article>
        </div>
        <div class="lab-grid">
          <section class="panel">
            <div class="panel-heading">
              <h2>Runtime configuration</h2>
              <span class="tag">EXPERIMENTAL PROFILE</span>
            </div>
            <div class="profile-name">
              {profileName}<small
                >Defaults are hypotheses, not verified WANGCL specifications.</small
              >
            </div>
            <div class="form-grid">
              <label
                >ESC mode<select bind:value={form.mode}
                  ><option>Unidirectional</option><option>Bidirectional</option></select
                ></label
              ><label
                >PWM output<select bind:value={form.output_pin}
                  ><option value={25}>GPIO25 · LEDC</option></select
                ></label
              >
              <label>Frequency <em>Hz</em><input type="number" bind:value={form.frequency} /></label
              ><label>Minimum pulse <em>µs</em><input type="number" bind:value={form.min} /></label
              ><label>Maximum pulse <em>µs</em><input type="number" bind:value={form.max} /></label
              ><label
                >Neutral pulse <em>µs</em><input type="number" bind:value={form.neutral} /></label
              ><label
                >Test range minimum <em>µs</em><input
                  type="number"
                  bind:value={form.test_min}
                /></label
              ><label
                >Test range maximum <em>µs</em><input
                  type="number"
                  bind:value={form.test_max}
                /></label
              ><label
                >Arming pulse <em>µs · blank = stop</em><input
                  type="number"
                  value={form.arming_pulse ?? ''}
                  oninput={(e) =>
                    (form.arming_pulse =
                      e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}
                /></label
              ><label
                >Arming dwell <em>ms</em><input
                  type="number"
                  bind:value={form.arming_duration_ms}
                /></label
              ><label
                >Ramp duration <em>ms</em><input
                  type="number"
                  bind:value={form.ramp_duration_ms}
                /></label
              ><label
                >Ramp step <em>µs</em><input type="number" bind:value={form.ramp_step_us} /></label
              ><label
                >Heartbeat timeout <em>ms</em><input
                  type="number"
                  bind:value={form.heartbeat_ms}
                /></label
              >
            </div>
            <div class="panel-footer">
              <button onclick={() => (form = { ...config })}>Read device values</button><button
                class="primary"
                disabled={!connected || telemetry?.state !== 'Disarmed' || telemetry?.signal}
                onclick={apply}>Apply configuration ↗</button
              >
            </div>
            <p class="hint">
              Disarm and disable signal before editing hardware parameters. GPIO25 is the supported
              pin for this firmware.
            </p>
          </section>
          <div class="right-stack">
            <section class="panel">
              <div class="panel-heading">
                <h2>PWM signal preview</h2>
                <span class="tag teal">COMMANDED</span>
              </div>
              <div class="wave-label">
                <span
                  >{telemetry?.signal
                    ? '3.3 V logic hypothesis'
                    : 'Signal OFF · constant low'}</span
                ><span>{telemetry?.config.frequency ?? 50} Hz · 16-bit</span>
              </div>
              <div class="wave">
                <svg viewBox="0 0 1000 88" role="img" aria-label="Commanded PWM waveform"
                  ><defs
                    ><pattern id="grid" width="50" height="22" patternUnits="userSpaceOnUse"
                      ><path
                        d="M 50 0 L 0 0 0 22"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="0.6"
                      /></pattern
                    ></defs
                  ><rect width="1000" height="88" fill="url(#grid)" /><polyline
                    points={waveform(
                      telemetry?.signal ?? false,
                      telemetry?.pulse_us ?? 1000,
                      telemetry?.period_us ?? 20000,
                    )}
                    fill="none"
                    stroke="var(--accent)"
                    stroke-width="3"
                  /></svg
                >
              </div>
              <div class="wave-label">
                <span>0 µs</span><span>{telemetry?.period_us.toFixed(0) ?? 20000} µs</span>
              </div>
              <p class="hint">
                No physical sensors attached. Verify voltage, timing and jitter with a logic
                analyser.
              </p>
            </section>
            <section class="panel">
              <div class="panel-heading">
                <h2>Operator controls</h2>
                <span class="status-text">{connected ? '● ONLINE' : '○ OFFLINE'}</span>
              </div>
              <div class="controls">
                <button disabled={!connected} onclick={() => void esc('arm', undefined, true)}
                  >ARM at configured pulse</button
                ><button
                  disabled={!connected || telemetry?.state !== 'Arming'}
                  onclick={() => void esc('confirm_armed', undefined, true)}
                  >Confirm physically armed</button
                ><button disabled={!connected} onclick={() => void esc('disarm')}>Disarm</button
                ><button disabled={!connected} onclick={() => void esc('signal', false)}
                  >Signal OFF</button
                >
              </div>
              <div class="pulse-control">
                <label
                  >Restricted command <em>µs</em><input type="number" bind:value={pulse} /></label
                ><button
                  disabled={!connected}
                  class="primary"
                  onclick={() => void esc('pwm', pulse, true)}>Set pulse</button
                ><button
                  disabled={!connected}
                  onclick={() => void esc('ramp', [pulse, form.ramp_duration_ms], true)}
                  >Ramp</button
                >
              </div>
              <div class="watchdog">
                <span class="connection-dot" class:online={view?.device.heartbeat}></span><b
                  >Heartbeat {view?.device.heartbeat ? 'enabled' : 'paused'}</b
                ><span>{telemetry?.watchdog_remaining_ms ?? '—'} ms remaining</span><button
                  disabled={!connected}
                  onclick={() => void call('heartbeat', { enabled: !view?.device.heartbeat })}
                  >{view?.device.heartbeat ? 'Pause' : 'Enable'}</button
                >
              </div>
              <p class="hint">
                Heartbeat stops if this UI stops polling. Never use elapsed dwell alone as evidence
                of physical arming.
              </p>
            </section>
            <section class="panel compact">
              <div class="panel-heading"><h2>Session information</h2></div>
              <div class="key-values">
                <span>Last acknowledged request</span><b>#{view?.device.last_ack ?? '—'}</b>
                <span>Last operator command</span><b>{view?.device.last_command ?? '—'}</b><span
                  >Protocol</span
                ><b>v{view?.device.device?.protocol_version ?? '—'}</b><span>Restricted range</span
                ><b>{config.test_min}–{config.test_max} µs</b><span>Firmware</span><b
                  >{view?.device.device?.firmware_version ?? 'Not connected'}</b
                >
              </div>
            </section>
          </div>
        </div>
      {:else if page === 'Devices'}
        <div class="two-grid">
          <section class="panel">
            <div class="panel-heading">
              <h2>Connect a device</h2>
              <button onclick={scan}>Rescan ↻</button>
            </div>
            <label
              >USB serial port or simulator<select bind:value={target}
                ><option value="simulator">Simulator · protocol v1 · no hardware</option><option
                  value="simulator-mismatch">Simulator · incompatible protocol</option
                ><option value="simulator-errors">Simulator · injected command errors</option
                >{#each ports as p}<option value={p.name}
                    >{p.name} · {p.label}{p.likely_esp32 ? ' · likely ESP32' : ''}</option
                  >{/each}</select
              ></label
            ><label
              >Manual serial path<input
                bind:value={target}
                placeholder="/dev/cu.usbserial-…"
              /></label
            >
            <div class="button-row">
              <button class="primary" onclick={connect}>Connect & handshake</button><button
                onclick={() => void call('disconnect')}>Disconnect</button
              >
            </div>
            <div class="connection-detail">
              <b>115200 baud · 8 data bits · no parity · 1 stop bit</b>
              <p>
                Automatic discovery enumerates ports without opening them. A physical connection
                requires explicit permission because serial control lines can reset some boards.
              </p>
            </div>
          </section>
          <section class="panel">
            <div class="panel-heading"><h2>Device capabilities</h2></div>
            {#if view?.device.device}<div class="key-values">
                {#each Object.entries(view.device.device) as [key, value]}<span
                    >{key.replaceAll('_', ' ')}</span
                  ><b>{Array.isArray(value) ? value.join(', ') : String(value)}</b>{/each}
              </div>{:else}<div class="empty">
                Connect a simulator or ESP32 to inspect its handshake.
              </div>{/if}
          </section>
        </div>
        <section class="panel">
          <div class="panel-heading">
            <h2>Environment health</h2>
            <button onclick={async () => (health = await call('doctor'))}>Run doctor</button>
          </div>
          {#each health as h}<div class="health-row">
              <span class:healthy={h.ready}>{h.ready ? '✓' : '!'}</span><b>{h.name}</b><code
                >{h.detail}</code
              >{#if !h.ready}<code>{h.remediation}</code>{/if}
            </div>{/each}{#if !health.length}<p class="hint">
              Check native Rust, Node, ESP-RS, SDK prerequisites and macOS development tools.
            </p>{/if}
        </section>
      {:else if page === 'Firmware'}
        <section class="panel firmware-hero">
          <div>
            <div class="eyebrow">BUILD → FLASH → VERIFY</div>
            <h2>Deploy with a deliberate safety gate.</h2>
            <p>
              Stop and disarm · release serial · locked build · espflash · reconnect · handshake ·
              verify version · remain disarmed
            </p>
          </div>
          <button class="primary large" disabled={view?.job.busy} onclick={() => job('build_flash')}
            >↥ Build & Flash</button
          >
        </section>
        <div class="two-grid">
          <section class="panel">
            <div class="panel-heading">
              <h2>Deployment target</h2>
              <span class="tag">XTENSA ESP32</span>
            </div>
            <label>Serial port<input bind:value={target} /></label><label
              >Expected firmware version<input bind:value={expectedVersion} /></label
            >
            <div class="button-row">
              <button disabled={view?.job.busy} onclick={() => job('build')}>Build only</button
              ><button disabled={view?.job.busy} onclick={() => job('flash_last')}
                >Flash last successful build</button
              >
            </div>
            <hr />
            <button onclick={chooseImage}>Select compatible local ELF…</button>
            <p class="hint">
              {image ?? '32-bit Xtensa ELF with Nathan protocol v1 marker required.'}
            </p>
            <div class="button-row">
              <button disabled={!image || view?.job.busy} onclick={() => job('flash_image')}
                >Flash selected image</button
              ><button disabled={view?.job.busy} onclick={() => job('reset')}>Reset device</button
              ><button disabled={view?.job.busy} onclick={() => job('clean')}
                >Clean firmware cache</button
              >
            </div>
          </section>
          <section class="panel">
            <div class="panel-heading"><h2>Build information</h2></div>
            <div class="key-values">
              <span>Status</span><b>{view?.job.status || 'No operation yet'}</b><span
                >Firmware version</span
              ><b>{view?.device.device?.firmware_version ?? '0.2.0 expected'}</b><span
                >Source Git commit</span
              ><b>{view?.device.device?.git_commit ?? 'Available after handshake'}</b><span
                >Build timestamp</span
              ><b>{view?.device.device?.build_timestamp ?? 'Available after handshake'}</b><span
                >Artifact</span
              ><b>{view?.job.artifact ?? 'target/xtensa-esp32-espidf/release/esc-lab'}</b>
            </div>
            <p class="hint">
              Launch never flashes or arms. Failed deployment, cancellation or reconnect cannot
              resume a throttle command. Battery power must remain disconnected during
              flashing/reset.
            </p>
          </section>
        </div>
        <section class="panel">
          <div class="panel-heading">
            <h2>Compiler & flashing output</h2>
            <button disabled={!view?.job.busy} onclick={() => void call('cancel_job')}
              >Cancel operation</button
            >
          </div>
          <pre class="terminal">{view?.job.logs.join('\n') ||
              'Build output will stream here.'}</pre>
        </section>
      {:else if page === 'Experiments'}
        <div class="experiment-layout">
          <section class="panel guide-list">
            <div class="panel-heading">
              <h2>Bench procedures</h2>
              <span class="tag">10 GUIDES</span>
            </div>
            {#each view?.templates || [] as e, i}<button
                class:chosen={selectedGuide === i}
                onclick={() => (selectedGuide = i)}
                ><span>{String(i + 1).padStart(2, '0')}</span>{e.name}</button
              >{/each}
          </section>
          <section class="panel">
            {#if guide}<div class="panel-heading">
                <h2>{guide.name}</h2>
                <span class="tag">OPERATOR LED</span>
              </div>
              <p>{guide.objective}</p>
              <h3>Preconditions</h3>
              <ul>
                {#each guide.preconditions as p}<li>{p}</li>{/each}
              </ul>
              <h3>Procedure & configured parameters</h3>
              <ol>
                {#each guide.steps as s}<li><code>{JSON.stringify(s)}</code></li>{/each}
              </ol>
              <h3>Expected behavior</h3>
              <p>{guide.expected}</p>
              <div class="button-row">
                <button
                  class="primary"
                  disabled={!connected || view?.device.experiment.active}
                  onclick={() => void startExperiment(guide!)}>Preview & run experiment</button
                ><button
                  onclick={() => {
                    designer = JSON.stringify(guide, null, 2);
                    page = 'Designer';
                  }}>Open in designer</button
                >
              </div>{/if}
          </section>
        </div>
        <section class="panel">
          <div class="panel-heading">
            <h2>Active run & observations</h2>
            <button onclick={stop}>Cancel & STOP</button>
          </div>
          <p>
            {view?.device.experiment.active
              ? `Step ${view.device.experiment.index} · ${view.device.experiment.record?.definition.name}`
              : 'No experiment running'}
          </p>
          {#if view?.device.experiment.waiting}<div class="banner notice">
              {view.device.experiment.waiting}
            </div>
            <label
              >Actual observations<textarea
                bind:value={actual}
                placeholder="Record motion, timing and behavior. Do not fabricate measurements."
              ></textarea></label
            ><label
              >Audible beep observations<textarea
                bind:value={beeps}
                placeholder="Pattern, pitch, count, timing…"
              ></textarea></label
            ><button class="primary" onclick={resume}
              >{view.device.experiment.calibration
                ? 'Review calibration authorization'
                : view.device.experiment.confirm_armed
                  ? 'Review physical arming confirmation'
                  : 'Record & continue'}</button
            >{/if}{#if !view?.device.experiment.active && view?.device.experiment.record}<div
              class="button-row"
            >
              <span>Classify observed result:</span
              >{#each ['pass', 'fail', 'inconclusive'] as outcome}<button
                  onclick={() => void call('experiment_outcome', { outcome })}>{outcome}</button
                >{/each}
            </div>{/if}
        </section>
        <section class="panel">
          <div class="panel-heading">
            <h2>Timestamped results</h2>
            <button onclick={() => void exportLogs()}>Export session JSON</button>
          </div>
          {#each view?.results.slice().reverse() || [] as r}<details>
              <summary
                ><span class="tag">{r.simulated ? 'SIMULATED' : 'PHYSICAL'}</span>
                {r.definition.name} · {r.outcome} · {utc(r.started_ms)}</summary
              >
              <pre>{JSON.stringify(r, null, 2)}</pre>
            </details>{/each}
        </section>
      {:else if page === 'Designer'}
        <section class="panel">
          <div class="panel-heading">
            <h2>Typed experiment definition</h2>
            <span class="tag">JSON · MAX 64 STEPS</span>
          </div>
          <p class="hint">
            configure · enable_pwm · disable_pwm · set_pulse · wait · confirm · observe · ramp ·
            stop · disarm · calibrate. Waits and ramps are bounded; firmware independently validates
            every command. Arming confirmation remains an operator step.
          </p>
          <textarea
            class="code-editor"
            bind:value={designer}
            spellcheck="false"
            aria-label="Experiment JSON"
          ></textarea>
          <div class="button-row">
            <button onclick={saveDesigner}>Validate & save new revision</button><button
              class="primary"
              disabled={!connected}
              onclick={runDesigner}>Preview & execute</button
            ><button onclick={() => download('experiment.json', designer)}>Export JSON</button
            ><label class="file-button"
              >Import JSON<input
                type="file"
                accept=".json"
                onchange={(e) => void importText(e, 'experiment')}
              /></label
            >
          </div>
        </section>
        <section class="panel">
          <div class="panel-heading"><h2>Saved experiments</h2></div>
          {#each view?.experiments || [] as e}<button
              class="saved-item"
              onclick={() => (designer = JSON.stringify(e, null, 2))}
              >{e.name}<span>{e.steps.length} steps ↗</span></button
            >{/each}
        </section>
      {:else if page === 'Profiles'}
        <div class="two-grid">
          <section class="panel">
            <div class="panel-heading">
              <h2>Local profile library</h2>
              <span class="tag">APPEND ONLY</span>
            </div>
            {#each view?.profiles || [] as p}<article class="profile-card">
                <h3>{p.name}</h3>
                <p>{p.notes}</p>
                <span>{p.config.mode} · {p.config.frequency} Hz · GPIO{p.config.output_pin}</span>
                <div class="evidence">
                  <b>Verified</b>
                  <p>{p.verified.join(' · ') || 'No hardware parameters verified.'}</p>
                  <b>Unverified</b>
                  <p>{p.unverified.join(' · ')}</p>
                </div>
                <div class="button-row">
                  <button onclick={() => useProfile(p)}>Load into laboratory</button><button
                    onclick={() => (profileText = JSON.stringify(p, null, 2))}
                    >Edit / duplicate</button
                  ><button onclick={() => download('esc-profile.json', JSON.stringify(p, null, 2))}
                    >Export</button
                  >
                </div>
              </article>{/each}
          </section>
          <section class="panel">
            <div class="panel-heading"><h2>Profile editor</h2></div>
            <p class="hint">
              Saving creates a revision and preserves previous verified observations. Runtime
              configuration still requires explicit Apply and ARM.
            </p>
            <textarea
              class="code-editor"
              bind:value={profileText}
              spellcheck="false"
              aria-label="Profile JSON"
            ></textarea>
            <div class="button-row">
              <button class="primary" onclick={saveProfile}>Save new revision</button><button
                onclick={() =>
                  (profileText = JSON.stringify(
                    {
                      name: 'New experimental profile',
                      config: { ...defaultConfig },
                      verified: [],
                      unverified: ['All signal and ESC parameters'],
                      notes: '',
                    },
                    null,
                    2,
                  ))}>Create profile</button
              ><button
                onclick={() =>
                  (profileText = JSON.stringify(
                    {
                      name: 'WANGCL 40A — experimental',
                      config: { ...defaultConfig },
                      verified: [],
                      unverified: ['All WANGCL signal assumptions'],
                      notes: 'Restored hypotheses, no hardware behavior verified.',
                    },
                    null,
                    2,
                  ))}>Restore defaults in editor</button
              ><label class="file-button"
                >Import<input
                  type="file"
                  accept=".json"
                  onchange={(e) => void importText(e, 'profile')}
                /></label
              >
            </div>
          </section>
        </div>
      {:else if page === 'Logs'}
        <section class="panel">
          <div class="panel-heading">
            <h2>Commanded telemetry over time</h2>
            <span class="tag">NO SENSOR MEASUREMENTS</span>
          </div>
          <div class="chart-grid">
            {#each [{ label: 'Pulse width · 500–2500 µs', points: historyPlot }, { label: 'Frequency · 0–400 Hz', points: frequencyPlot }, { label: 'Duty · 0–100 %', points: dutyPlot }, { label: 'State · Boot → EmergencyStop', points: statePlot }] as chart}<div
              >
                <div class="metric-label">{chart.label}</div>
                <svg viewBox="0 0 800 160" role="img" aria-label={chart.label}
                  ><polyline
                    points={chart.points}
                    fill="none"
                    stroke="var(--accent)"
                    stroke-width="2"
                  /></svg
                >
              </div>{/each}
          </div>
          <div class="transition-list">
            {#each samples.filter((t, i) => i === 0 || samples[i - 1].state !== t.state) as t}<span
                >{t.timestamp_ms} ms → {t.state}</span
              >{/each}
          </div>
        </section>
        <section class="panel">
          <div class="panel-heading">
            <h2>Structured session history</h2>
            <div class="button-row">
              <button onclick={() => void exportLogs()}>Export JSON</button><button
                onclick={() => void exportLogs(true)}>Export CSV</button
              ><button
                onclick={() =>
                  void call<string>('export_logs', { csv: false })
                    .then((t) => navigator.clipboard.writeText(t))
                    .catch((e) => (error = String(e)))}>Copy</button
              >
            </div>
          </div>
          <div class="log-filters">
            <input
              bind:value={filter}
              placeholder="Search commands, responses and errors…"
              aria-label="Search logs"
            /><label class="check"
              ><input type="checkbox" bind:checked={onlyErrors} />Errors only</label
            >
          </div>
          <div class="log-list">
            {#each entries.slice().reverse() as l}<details class:error-line={l.level === 'error'}>
                <summary
                  ><time>{new Date(l.timestamp_ms).toLocaleTimeString()}</time><span class="tag"
                    >{l.category}</span
                  ><span>{l.message}</span></summary
                >{#if l.response}<pre>{JSON.stringify(l.response, null, 2)}</pre>{/if}
              </details>{/each}
          </div>
        </section>
        <section class="panel">
          <div class="panel-heading">
            <h2>Interactive serial console</h2>
            <span class="tag">LEGACY COMMANDS → STRUCTURED REQUESTS</span>
          </div>
          <form
            class="console-input"
            onsubmit={(e) => {
              e.preventDefault();
              void consoleSend();
            }}
          >
            <span>›</span><input
              bind:value={commandLine}
              placeholder="HELP, STATUS, ARM, PWM 1010…"
              aria-label="Serial command"
            /><button type="submit" disabled={!connected}>Review & send</button>
          </form>
          <p class="hint">
            Raw firmware lines remain available in an external serial monitor when this app has
            released the port.
          </p>
        </section>
      {/if}
      <footer>
        <span>NATHAN / ENGINEERING LABORATORY</span><span
          >{view?.data_directory || 'Local workspace'} · No certified safety protection</span
        >
      </footer>
    </main>
    <div class="statusbar">
      <span
        ><i class="connection-dot" class:online={connected}></i>{connected
          ? view?.device.target
          : 'Disconnected'} <b>115200 baud</b></span
      ><span
        >{simulation ? 'SIMULATION ONLY · ' : ' '}{telemetry?.state ?? 'No active device'} · {telemetry?.signal
          ? 'PWM ON'
          : 'PWM OFF'} · Protocol v{view?.device.device?.protocol_version ?? '—'}</span
      >
    </div>
  </div>
  {#if confirmation}<div class="modal-backdrop">
      <dialog use:mountDialog class="modal" aria-labelledby="confirm-title">
        <div class="eyebrow">EXPLICIT OPERATOR APPROVAL</div>
        <h2 id="confirm-title">{confirmation.title}</h2>
        <pre>{confirmation.body}</pre>
        <label class="check"
          ><input type="checkbox" bind:checked={consent} />I reviewed this action, secured the
          unloaded motor, and have an accessible physical battery disconnect.</label
        >{#if confirmation.physical}<label class="check"
            ><input type="checkbox" bind:checked={batterySafe} />The ESC battery is physically
            disconnected and the red BEC wire is insulated.</label
          >{/if}
        <div class="button-row">
          <button
            class="emergency"
            onclick={() => {
              confirmation = null;
              void stop();
            }}>■ STOP now</button
          >
          <button onclick={() => (confirmation = null)}>Cancel</button><button
            class="primary"
            disabled={!consent || (confirmation.physical && !batterySafe)}
            onclick={accept}>Authorize this action</button
          >
        </div>
      </dialog>
    </div>{/if}
</div>
