<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { defaultConfig, filteredLogs, type Config, type View, type Port } from './models';
  import {
    compatible,
    requestedPulse,
    supportedPercent,
    throttleQueue,
    draftIssue,
  } from './transmitter';
  import { compatiblePorts } from './ux';
  import PwmSelfTest from './PwmSelfTest.svelte';
  import Gy91Sensor from './Gy91Sensor.svelte';
  import './style.css';
  let view: View | null = null,
    ports: Port[] = [],
    target = '',
    screen: 'setup' | 'control' | 'rocket' = 'setup';
  let settings = { ...defaultConfig },
    loaded = false,
    connection = 0,
    polling = false,
    busy = false,
    error = '',
    notice = '';
  let throttle = 0,
    profileName = 'My ESC settings',
    selectedProfile = '',
    errorsOnly = false,
    verbose = false;
  let modal: {
      title: string;
      body: string;
      physical: boolean;
      action: () => Promise<void>;
    } | null = null,
    consent = false;
  let armingSince = 0,
    armingRemaining = 0,
    lastControllerError = '';
  let theme = localStorage.getItem('rc-theme') || 'dark';
  $: connected = !!view?.device.connected;
  $: simulated = !!view?.device.simulated;
  $: ready = compatible(view) && !view?.restoring_settings;
  $: telemetry = view?.device.telemetry;
  $: state = telemetry?.state || 'Boot';
  $: active = ready && connected && ['Ready', 'Running'].includes(state) && !!telemetry?.signal;
  $: latched = ['EmergencyStop', 'Fault'].includes(state);
  $: installing = !!view?.job.busy;
  $: config = telemetry?.config || settings;
  $: limit = supportedPercent(config);
  $: requested = requestedPulse(config, throttle);
  $: outside = requested < config.test_min || requested > config.test_max;
  $: status = !connected
    ? 'Disconnected'
    : latched
      ? state === 'Fault'
        ? 'Fault latched'
        : 'Emergency STOP latched'
      : state === 'Calibrating'
        ? 'Calibration practice'
        : state === 'Arming'
          ? 'Waiting for arming confirmation'
          : active
            ? throttle === 0
              ? 'Zero throttle · signal active'
              : 'Throttle command active'
            : 'Motor control disabled';
  async function call<T = unknown>(
    command: string,
    args: Record<string, unknown> = {},
  ): Promise<T> {
    try {
      return await invoke<T>(command, args);
    } catch (e) {
      error = String(e);
      throw e;
    }
  }
  async function refresh() {
    if (polling) return;
    polling = true;
    try {
      view = await invoke<View>('snapshot');
      if (!target && view.device.target) target = view.device.target;
      const id =
        (view.device as View['device'] & { connection_id?: number }).connection_id ||
        (view.device.connected ? 1 : 0);
      if (compatible(view) && !view.restoring_settings) {
        if (connection !== id) {
          screen = 'control';
          connection = id;
          throttle = 0;
          loaded = false;
          if (
            view.device.telemetry?.signal &&
            ['Arming', 'Ready', 'Running', 'Calibrating'].includes(view.device.telemetry.state)
          ) {
            await call('emergency_stop');
            notice =
              'A previous control session was active. STOP requested; recover explicitly before enabling.';
          }
        }
        if (!loaded && view.device.telemetry) {
          const saved = view.profiles.find((p) => p.name === view?.selected_profile);
          const device = view.device.device;
          const sameController =
            !!device?.device_id &&
            saved?.device?.device_id === device.device_id &&
            saved.device.simulated === device.simulated &&
            saved.device.protocol_version === device.protocol_version;
          settings = { ...(sameController ? saved!.config : view.device.telemetry.config) };
          if (sameController && saved) {
            profileName = saved.name;
            selectedProfile = saved.name;
          }
          loaded = true;
        }
      }
      if (!view.device.connected) {
        connection = 0;
        throttle = 0;
      }
      if (view.device.telemetry && !['Ready', 'Running'].includes(view.device.telemetry.state))
        throttle = 0;
      if (view.device.connected && view.device.telemetry?.state === 'Arming') {
        if (!armingSince) armingSince = Date.now();
        armingRemaining = Math.max(
          0,
          view.device.telemetry.config.arming_duration_ms - (Date.now() - armingSince),
        );
      } else {
        armingSince = 0;
        armingRemaining = 0;
      }
      const rejected = [...view.device.history]
        .reverse()
        .find((event) => event.level === 'error' && event.response?.ok === false);
      if (rejected) {
        const key = `${id}:${rejected.timestamp_ms}:${rejected.message}`;
        if (key !== lastControllerError) {
          lastControllerError = key;
          error = rejected.message;
        }
      }
      if (view.device.error) error = view.device.error;
    } catch (e) {
      error = String(e);
    } finally {
      polling = false;
    }
  }
  async function scan() {
    try {
      const detected = await call<Port[]>('ports');
      const previous = target;
      const candidates = compatiblePorts(detected);
      const selection = previous || (candidates.length === 1 ? candidates[0].name : '');
      ports = detected;
      // Update options before selecting: native WebKit can otherwise display the first
      // option while the bound value still has no selection.
      await tick();
      if (!target || target === previous) target = selection;
    } catch {
      /* error is visible */
    }
  }
  function ask(title: string, body: string, action: () => Promise<void>, physical = true) {
    consent = false;
    modal = { title, body, action, physical };
  }
  async function accept() {
    if (!modal) return;
    const fn = modal.action;
    modal = null;
    busy = true;
    error = '';
    try {
      await fn();
      await refresh();
    } catch {
      /* visible error */
    } finally {
      busy = false;
    }
  }
  function dialog(node: HTMLDialogElement) {
    node.showModal();
    return {
      destroy() {
        node.close();
      },
    };
  }
  function connect(practice = false) {
    if (practice) {
      target = 'simulator';
      void call('connect', { target, authorized: false })
        .then(refresh)
        .catch(() => {});
      return;
    }
    ask(
      'Connect controller',
      'Opening USB can reset the ESP32. Disconnect the ESC battery before connecting.',
      async () => {
        await call('connect', { target, authorized: true });
        loaded = false;
      },
    );
  }
  function install() {
    const port = target;
    ask(
      'Build & Flash firmware',
      `Install the ESP32 firmware on ${port}. Disconnect the ESC battery. The app will build, flash and reconnect with motor output disabled.`,
      async () => {
        await call('firmware_job', {
          request: {
            action: 'build_flash',
            port,
            authorized: true,
            physically_safe: true,
            image: null,
            expected_version: '0.2.0',
          },
        });
      },
    );
  }
  const sliderQueue = throttleQueue(
    (value) => void setThrottle(value),
    () => active && !busy,
  );
  function queueSlider(value: number) {
    const pulse = requestedPulse(config, value);
    if (pulse < config.test_min || pulse > config.test_max) {
      sliderQueue.cancel();
      void setThrottle(value);
      return;
    }
    throttle = value;
    sliderQueue.enqueue(value);
  }
  async function stop() {
    modal = null;
    sliderQueue.cancel();
    throttle = 0;
    notice =
      'STOP requested. Use the physical battery disconnect for independent emergency stopping.';
    await call('emergency_stop')
      .then(refresh)
      .catch(() => {});
  }
  async function control(action: Record<string, unknown>) {
    if (action.type !== 'set_throttle') sliderQueue.cancel();
    error = '';
    await call('transmitter_control', { action, authorized: true });
    await refresh();
  }
  function enable() {
    ask(
      'Enable motor control',
      `Secure the unloaded motor, remove any propeller or driven load, and keep the battery disconnect accessible. ${config.mode === 'Unidirectional' ? 'Enabling explicitly permits this session’s 1000–1252 µs range: 0% stops, 1% requests 1216 µs and 100% requests 1252 µs. ' : ''}This starts the configured ${config.arming_pulse ?? (config.mode === 'Bidirectional' ? config.neutral : config.min)} µs arming pulse. A connection or elapsed dwell does not prove ESC arming. Throttle remains zero until physical arming is confirmed.`,
      async () => {
        throttle = 0;
        await control({ type: 'enable' });
      },
      !simulated,
    );
  }
  function confirmArmed() {
    ask(
      'Confirm observed ESC arming',
      'Confirm only if you recognise and observed the physical armed indication for this ESC. Silence and elapsed time alone are insufficient. No throttle command is sent by this confirmation.',
      async () => {
        await control({ type: 'confirm_armed' });
      },
      !simulated,
    );
  }
  function recover() {
    ask(
      'Recover STOP / fault',
      'Disconnect the ESC battery and inspect the bench. Recovery leaves the controller disarmed with signal disabled. No previous throttle or experiment resumes.',
      async () => {
        throttle = 0;
        await control({ type: 'recover' });
      },
      !simulated,
    );
  }
  async function setThrottle(value: number) {
    if (!Number.isInteger(value) || value < 0 || value > 100) {
      error = 'Enter a whole throttle percentage from 0 to 100.';
      return;
    }
    sliderQueue.cancel();
    const pulse = requestedPulse(config, value);
    if (pulse < config.test_min || pulse > config.test_max) {
      error = `${value}% requests ${pulse} µs. Firmware allows ${config.test_min}–${config.test_max} µs (${limit}% maximum with this span). Command not sent; no clipping.`;
      return;
    }
    throttle = value;
    await control({ type: 'set_throttle', percent: value }).catch(() => {});
  }
  async function apply() {
    const issue = draftIssue(settings);
    if (issue) {
      error = issue;
      return;
    }
    busy = true;
    error = '';
    try {
      await call('workflow_apply', { config: settings });
      notice = 'Settings acknowledged by controller. Motor remains disabled.';
      await refresh();
    } catch {
      /* visible */
    } finally {
      busy = false;
    }
  }
  async function save() {
    const issue = draftIssue(settings);
    if (issue) {
      error = issue;
      return;
    }
    busy = true;
    try {
      await call('transmitter_save', { name: profileName, config: settings });
      notice = 'Settings saved. Live output and arming are never saved.';
      await refresh();
    } catch {
      /* visible */
    } finally {
      busy = false;
    }
  }
  async function loadProfile() {
    busy = true;
    try {
      settings = await call<Config>('transmitter_load', { name: selectedProfile });
      notice = 'Saved settings applied; motor disabled.';
      await refresh();
    } catch {
      /* visible */
    } finally {
      busy = false;
    }
  }
  function defaults() {
    settings = { ...defaultConfig };
    notice = 'Defaults restored to the draft. Apply settings to send them to the controller.';
  }
  function changeScreen(next: 'setup' | 'control' | 'rocket') {
    if (next !== 'control' && connected && telemetry?.signal && !latched) {
      ask(
        `Open ${next === 'rocket' ? 'Rocket' : 'Setup'} with motor disabled`,
        'Motor control will be disabled before leaving Controller.',
        async () => {
          await control({ type: 'disable' });
          if (!view?.device.telemetry?.signal) screen = next;
        },
        false,
      );
    } else screen = next;
  }
  function toggleTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
    localStorage.setItem('rc-theme', theme);
  }
  function download() {
    void call<string>('export_logs', { csv: false })
      .then((text) => {
        const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
        const a = document.createElement('a');
        a.href = url;
        a.download = 'nathan-diagnostics.json';
        a.click();
        URL.revokeObjectURL(url);
      })
      .catch(() => {});
  }
  onMount(() => {
    void refresh();
    void scan();
    const timer = setInterval(() => void refresh(), 300),
      scanner = setInterval(() => void scan(), 5000);
    const hidden = () => {
      if (document.hidden && telemetry?.signal) void stop();
    };
    document.addEventListener('visibilitychange', hidden);
    return () => {
      sliderQueue.cancel();
      clearInterval(timer);
      clearInterval(scanner);
      document.removeEventListener('visibilitychange', hidden);
    };
  });
</script>

<svelte:head
  ><title>Nathan · Motor Controller</title><meta
    name="description"
    content="A simple RC-style ESC transmitter for unloaded motor testing."
  /></svelte:head
>
<div class="app" data-theme={theme}>
  <header>
    <div class="brand">
      <span class="brand-mark">N</span><span>NATHAN<small>MOTOR CONTROLLER</small></span>
    </div>
    <nav aria-label="Primary navigation">
      <button class:current={screen === 'setup'} onclick={() => changeScreen('setup')}>Setup</button
      ><button
        class:current={screen === 'control'}
        disabled={!ready}
        onclick={() => changeScreen('control')}>Controller</button
      >
      <button class:current={screen === 'rocket'} onclick={() => changeScreen('rocket')}
        >Rocket</button
      >
    </nav>
    <div class="header-tools">
      <span class="connection-pill"
        ><i class:online={connected}></i>{connected
          ? simulated
            ? 'Practice controller'
            : 'ESP32 connected'
          : 'Not connected'}</span
      ><button class="theme-button" aria-label="Toggle theme" onclick={toggleTheme}
        >{theme === 'dark' ? '☼' : '☾'}</button
      >
    </div>
  </header>
  <main>
    {#if simulated}<div class="practice-banner">
        PRACTICE MODE · Full throttle interface · No physical output
      </div>{/if}
    {#if error}<div class="alert error" role="alert">
        <strong>Command needs attention</strong><span>{error}</span><button
          aria-label="Dismiss error"
          onclick={() => (error = '')}>×</button
        >
      </div>{/if}
    {#if notice}<p class="notice" role="status">{notice}</p>{/if}
    {#if screen === 'setup'}
      <div class="page-heading">
        <div>
          <span class="eyebrow">SETUP · USB SERIAL</span>
          <h1>Your controller,<br />ready when you are.</h1>
          <p>Connect once. Keep settings. Enable the motor deliberately.</p>
        </div>
        <span class="board-label">ESP32 / USB / GPIO25</span>
      </div>
      <section class="card setup-card">
        <div class="section-top">
          <div>
            <span class="eyebrow">USB CONNECTION</span>
            <h2>ESP32 controller</h2>
          </div>
          <button class="quiet" onclick={scan}>↻ Refresh</button>
        </div>
        <label
          >Device<select aria-label="Device" bind:value={target} disabled={busy || installing}
            ><option value=""
              >{compatiblePorts(ports).length
                ? 'Select an ESP32 controller'
                : 'No ESP32 found'}</option
            >{#each compatiblePorts(ports) as port}<option value={port.name}
                >{port.label} — {port.name}</option
              >{/each}{#if target && !ports.some((p) => p.name === target)}<option value={target}
                >{target.startsWith('simulator') ? 'Practice controller' : target}</option
              >{/if}</select
          ></label
        >
        <dl class="setup-facts">
          <div>
            <dt>Connection</dt>
            <dd>
              {connected ? 'Connected' : view?.device.connecting ? 'Connecting…' : 'Disconnected'}
            </dd>
          </div>
          <div>
            <dt>Firmware</dt>
            <dd>
              {view?.device.device?.firmware_version || 'Not checked'}
              {connected
                ? view?.restoring_settings
                  ? '· restoring saved settings'
                  : ready
                    ? '· compatible'
                    : '· update required'
                : ''}
            </dd>
          </div>
          <div>
            <dt>Output</dt>
            <dd>{telemetry?.signal ? 'Signal active' : 'Signal disabled'}</dd>
          </div>
        </dl>
        <div class="button-row">
          <button class="primary" disabled={!target || busy || installing} onclick={() => connect()}
            >Connect</button
          ><button
            class="secondary"
            disabled={!connected || installing}
            onclick={() =>
              void call('disconnect')
                .then(refresh)
                .catch(() => {})}>Disconnect</button
          ><button
            class="secondary"
            disabled={!target || target.startsWith('simulator') || installing || busy}
            onclick={install}>Build & Flash</button
          >
        </div>
        {#if !target}<p class="hint">
            Select an ESP32 device above to enable Connect and Build &amp; Flash.
          </p>
        {:else if busy}<p class="hint" role="status">
            Waiting for the current action to finish.
          </p>{/if}
        {#if installing}<div class="install-progress" role="status">
            <span class="spinner"></span>
            <div>
              <strong>{view?.job.phase}</strong>
              <p>USB stays connected. Motor output stays disabled.</p>
            </div>
            <button class="quiet" onclick={() => void call('cancel_job')}>Cancel</button>
          </div>{/if}
        {#if view?.job.status.startsWith('Failed')}<p class="error">{view.job.status}</p>{/if}
        {#if ready}<button class="primary continue" onclick={() => (screen = 'control')}
            >Continue to Controller →</button
          >{/if}
        <button class="practice-link" disabled={installing} onclick={() => connect(true)}
          >No hardware? Open practice controller →</button
        >
      </section>
      <section class="card">
        <h3>Motor command range</h3>
        <p>
          Bench-observed starting command: 1216 µs. Controller mapping: 0% = 1000 µs (stop), 1% =
          1216 µs, 100% = 1252 µs. Intermediate values are rounded to whole microseconds;
          percentages are not measured RPM.
        </p>
        <button
          disabled={!ready || busy || state !== 'Disarmed' || !!telemetry?.signal}
          onclick={() =>
            ask(
              'Apply 1216–1252 µs motor range',
              'Explicitly permit commands up to 1252 µs for this connection. Motor stays disarmed. This does not calibrate the ESC or prove a safe speed. Saved profiles do not restore this extended authority.',
              async () => {
                await control({ type: 'configure_motor_range' });
                settings = { ...config };
                notice = 'Motor range acknowledged. Enable and confirm arming before throttle.';
              },
            )}
        >
          Apply motor range · 1% = 1216 / 100% = 1252 µs</button
        >
      </section>
      <details class="advanced card">
        <summary>Advanced setup <span>Settings, saved profiles & calibration</span></summary>
        <p class="hint">
          50 Hz, 1000 µs stop, 1500 µs neutral and 2000 µs maximum are experimental assumptions—not
          verified WANGCL specifications. Runtime changes require Disarmed and signal OFF. GPIO25 is
          the only supported output in this firmware.
        </p>
        <div class="settings-heading">
          <h3>Controller settings</h3>
          <span class="tag">Draft ≠ live throttle</span>
        </div>
        <div class="settings-grid">
          <label
            >Operating mode<select bind:value={settings.mode}
              ><option value="Unidirectional">Unidirectional · aircraft style</option><option
                value="Bidirectional">Bidirectional · experimental</option
              ></select
            ><small>Does not program reverse support into the ESC.</small></label
          ><label
            >Output GPIO<select bind:value={settings.output_pin}
              ><option value={25}>GPIO25 · supported</option></select
            ><small>Other GPIOs require a different firmware build.</small></label
          >
          {#each [{ key: 'frequency', label: 'PWM frequency · Hz' }, { key: 'min', label: 'Minimum / stop pulse · µs' }, { key: 'max', label: 'Maximum pulse · µs' }, { key: 'neutral', label: 'Neutral pulse · µs' }, { key: 'test_min', label: 'Operating minimum · µs' }, { key: 'test_max', label: 'Operating maximum · µs' }, { key: 'arming_duration_ms', label: 'Arming dwell · ms' }, { key: 'heartbeat_ms', label: 'Heartbeat timeout · ms' }] as field}<label
              >{field.label}<input
                type="number"
                min="0"
                step="1"
                aria-label={field.label}
                bind:value={settings[field.key as keyof Config]}
              /><small>Acknowledged: {telemetry?.config[field.key as keyof Config] ?? '—'}</small
              ></label
            >{/each}
          <label
            >Startup pulse override · µs<input
              type="number"
              placeholder="Use stop / neutral"
              bind:value={settings.arming_pulse}
            /><small
              >Effective pulse: {settings.arming_pulse ??
                (settings.mode === 'Bidirectional' ? settings.neutral : settings.min)} µs. Arming pulse
              precedes throttle; neutral is the bidirectional zero.</small
            ></label
          >
        </div>
        {#if settings.test_min === settings.test_max}<p class="error">
            Operating minimum and maximum are identical; only one pulse is available.
          </p>{/if}
        <p class="hint">
          The unidirectional controller uses 1–100% = 1216–1252 µs; operating limits restrict
          permitted commands. Neither setting is a live motor command. The current physical policy
          allows the initial conservative range and rejects unsupported extensions.
        </p>
        <div class="button-row">
          <button
            class="primary"
            disabled={!ready || busy || state !== 'Disarmed' || !!telemetry?.signal}
            onclick={apply}>Apply settings</button
          ><button class="secondary" onclick={defaults}>Restore defaults</button>
        </div>
        <div class="profile-grid">
          <label>Settings name<input bind:value={profileName} maxlength="120" /></label><button
            class="secondary"
            disabled={!ready || busy}
            onclick={save}>Save settings</button
          ><label
            >Saved profile<select bind:value={selectedProfile}
              ><option value="">Choose saved settings</option
              >{#each view?.profiles || [] as profile}<option value={profile.name}
                  >{profile.name}</option
                >{/each}</select
            ></label
          ><button
            class="secondary"
            disabled={!ready ||
              !selectedProfile ||
              busy ||
              state !== 'Disarmed' ||
              !!telemetry?.signal}
            onclick={loadProfile}>Load saved profile</button
          >
        </div>
        <details class="calibration">
          <summary>Throttle endpoint calibration</summary>
          <p>
            Normal power-on uses a low pulse, then waits for the ESC’s armed indication. Endpoint
            calibration teaches pulse limits. Programming mode changes ESC options. They are
            separate procedures, and a high pulse at power-on may enter calibration or programming
            on some ESCs.
          </p>
          <p>
            No verified manufacturer procedure has been identified for this particular WANGCL unit.
            A third-party listing is not sufficient to approve a full-throttle sequence. Physical
            calibration is unavailable until applicable instructions are verified. It is not
            required on every startup.
          </p>
          <a href="https://manuals.plus/asin/B0B4K39KHZ" target="_blank" rel="noreferrer"
            >Research reference · unverified third-party instructions ↗</a
          >
          <div class="button-row">
            <button
              class="secondary"
              disabled={!simulated || state !== 'Disarmed' || !!telemetry?.signal}
              onclick={() =>
                ask(
                  'Calibration practice',
                  'Practice the firmware calibration sequence in simulation only. This does not verify WANGCL instructions or change any physical ESC.',
                  async () => {
                    await control({ type: 'simulate_calibration' });
                  },
                  false,
                )}>Practice calibration</button
            ><button disabled title="Verified applicable manufacturer instructions are unavailable"
              >Physical calibration unavailable</button
            >
          </div>
        </details>
        <details>
          <summary>Installation details</summary>
          <pre>{view?.job.logs.join('\n') || 'No installation in this session.'}</pre>
        </details>
      </details>
    {:else if screen === 'rocket'}
      <div class="card">
        <h1 style="font-size:1.5rem;margin:0">
          Rocket <span class="eyebrow">GY-91 · BENCH VISUALIZATION</span>
        </h1>
        {#if !ready}<p>Connect a compatible ESP32 in Setup to start readings.</p>{/if}
        <Gy91Sensor rocket device={view?.device} onRefresh={refresh} />
      </div>
    {:else}
      <div class="page-heading control-heading">
        <div>
          <span class="eyebrow">MANUAL TRANSMITTER</span>
          <h1>In your control.</h1>
          <p>A throttle command. Not measured RPM or motor power.</p>
        </div>
        <span class="mode-label"
          >{simulated
            ? 'SIMULATION'
            : config.mode === 'Unidirectional'
              ? 'AIRCRAFT STYLE'
              : 'FORWARD FROM NEUTRAL'}</span
        >
      </div>
      <div class="control-grid">
        <section class="card throttle-card" aria-label="Throttle transmitter">
          <div class="section-top">
            <span class="eyebrow">THROTTLE COMMAND</span><span class="tag" class:enabled={active}
              >{status}</span
            >
          </div>
          <div class="throttle-readout">
            <strong>{throttle}<span>%</span></strong>
            <div><b>{telemetry?.pulse_us ?? '—'} µs</b><span>commanded pulse</span></div>
          </div>
          <label class="slider-label" for="throttle"
            >Throttle<span>0 · stop; 1–100% · 1216–1252 µs</span></label
          ><input
            id="throttle"
            class="throttle-slider"
            type="range"
            min="0"
            max="100"
            step="1"
            value={throttle}
            disabled={!active || busy}
            oninput={(event) => {
              queueSlider(Number(event.currentTarget.value));
              event.currentTarget.value = String(throttle);
            }}
          />
          <div class="scale">
            <span>0 · stop / neutral</span><span>100 · 1252 µs</span>
          </div>
          <div class="presets" aria-label="Throttle presets">
            {#each [0, 1, 10, 25, 50, 100] as percent}<button
                class:chosen={throttle === percent}
                class:outside={requestedPulse(config, percent) > config.test_max}
                disabled={!active || busy}
                onclick={() => void setThrottle(percent)}>{percent}%</button
              >{/each}
          </div>
          <div class="fine-control">
            <button
              aria-label="Decrease throttle"
              disabled={!active || throttle <= 0 || busy}
              onclick={() => void setThrottle(throttle - 1)}>−</button
            ><label
              >Direct throttle · %<input
                aria-label="Throttle percentage"
                type="number"
                min="0"
                max="100"
                step="1"
                value={throttle}
                disabled={!active || busy}
                onchange={(event) => {
                  void setThrottle(
                    event.currentTarget.value.trim() === ''
                      ? NaN
                      : Number(event.currentTarget.value),
                  );
                  event.currentTarget.value = String(throttle);
                }}
              /></label
            ><button
              aria-label="Increase throttle"
              disabled={!active || throttle >= 100 || busy}
              onclick={() => void setThrottle(throttle + 1)}>+</button
            >
          </div>
          <div class="range-note">
            <span class="range-dot"></span>
            <p>
              {simulated
                ? 'Practice allows the full 0–100% interface.'
                : `Physical commands currently limited to 0–${limit}% (${config.test_min}–${config.test_max} µs). Enable motor control to explicitly apply the 1252 µs session range. Higher requests are rejected, not clipped.`}
            </p>
          </div>
          {#if outside}<p class="error">
              Requested {throttle}% = {requested} µs is outside operating limits. It was not sent.
            </p>{/if}
        </section>
        <aside class="control-side">
          <section class="card motor-card">
            <span class="eyebrow">MOTOR AUTHORITY</span>
            <h2>
              {!ready
                ? 'Reconnect controller'
                : latched
                  ? 'Recovery required'
                  : active
                    ? 'Control enabled'
                    : state === 'Arming'
                      ? 'Observe the ESC'
                      : 'Start deliberately.'}
            </h2>
            <p>
              {!ready
                ? 'Connection unavailable. Reconnect in Setup; a previous throttle command will not resume.'
                : latched
                  ? 'STOP is latched. Explicit recovery leaves signal and motor control disabled.'
                  : state === 'Arming'
                    ? 'The arming pulse is active. Connect ESC power only when the bench is ready, then observe its physical armed indication.'
                    : active
                      ? 'Zero throttle retains the stop / neutral pulse. Disable control turns the signal off.'
                      : 'Connected does not mean armed. Enable starts the arming pulse; throttle stays zero.'}
            </p>
            {#if !ready}<button class="secondary" onclick={() => changeScreen('setup')}
                >Reconnect in Setup</button
              >{:else if latched}<button class="primary" onclick={recover}
                >Recover STOP / fault</button
              >{:else if state === 'Arming'}<button
                class="primary"
                disabled={busy || armingRemaining > 0}
                onclick={confirmArmed}>Confirm observed arming</button
              ><button class="secondary" onclick={() => void control({ type: 'disable' })}
                >Disable motor control</button
              >{:else if active || telemetry?.signal}<button
                class="secondary wide"
                onclick={() => void control({ type: 'disable' })}>Disable motor control</button
              >{:else}<button
                class="primary wide"
                disabled={!ready || busy || state !== 'Disarmed'}
                onclick={enable}>Enable motor control</button
              >{/if}
            {#if state === 'Arming' && armingRemaining > 0}<p class="hint">
                Arming pulse dwell: {Math.ceil(armingRemaining / 1000)} s remaining. Physical confirmation
                is still required afterwards.
              </p>{/if}
            <dl class="signal-facts">
              <div>
                <dt>Signal</dt>
                <dd>{!connected ? 'Unknown' : telemetry?.signal ? 'Enabled' : 'Disabled'}</dd>
              </div>
              <div>
                <dt>PWM</dt>
                <dd>{config.frequency} Hz · GPIO{config.output_pin}</dd>
              </div>
              <div>
                <dt>Controller</dt>
                <dd>{connected ? 'Connected' : 'Disconnected'}</dd>
              </div>
            </dl>
          </section>
          <div class="bench-note">
            <span>UNLOADED BENCH ONLY</span>
            <p>
              Secure the motor. Remove the propeller and driven load. Keep the ESC battery
              disconnect accessible.
            </p>
          </div>
        </aside>
      </div>
    {/if}
    <details class="advanced diagnostics card">
      <summary>Advanced diagnostics <span>Timing, local logs & export</span></summary>
      <p>
        Firmware state: <b>{state}</b> · requested {config.frequency} Hz · {telemetry?.pulse_us ??
          '—'} µs · {telemetry?.duty_counts ?? '—'} counts · {telemetry?.duty_percent?.toFixed(4) ??
          '—'}% duty. These values are calculated commands or SDK readback, not physical
        measurements.
      </p>
      <p class="hint">
        {view?.device.health?.heartbeats_ok || 0} heartbeats acknowledged · {view?.device.health
          ?.rejected_frames || 0} rejected serial frames.
      </p>
      <div class="log-tools">
        <label class="check"><input type="checkbox" bind:checked={errorsOnly} />Errors only</label
        ><label class="check"
          ><input type="checkbox" bind:checked={verbose} />Full protocol logs</label
        ><button class="secondary" onclick={download}>Export Diagnostics</button>
      </div>
      <div class="event-log" aria-label="Diagnostic events">
        {#each filteredLogs(verbose ? view?.device.protocol_history || [] : view?.device.history || [], '', errorsOnly, true).slice(-100) as event}<div
            class:error-line={event.level === 'error'}
          >
            <time>{new Date(event.timestamp_ms).toLocaleTimeString('en-GB')}</time><span
              >{event.message}</span
            >
          </div>{:else}<p>No matching events.</p>{/each}
      </div>
      {#if screen !== 'rocket'}<details>
          <summary>GY-91 sensor · live motion</summary>
          <Gy91Sensor device={view?.device} onRefresh={refresh} />
        </details>{/if}
      <details>
        <summary>Isolated PWM loopback · ESC must be disconnected</summary><PwmSelfTest
          device={view?.device}
          onRefresh={refresh}
        />
      </details>
    </details>
  </main>
  <footer>
    <div>
      <strong>{status}</strong><span
        >{!connected
          ? 'Signal state unavailable'
          : telemetry?.signal
            ? 'PWM signal active'
            : 'PWM signal disabled'} · throttle is a command, not measured speed</span
      >
    </div>
    <button class="stop-button" onclick={stop} disabled={!connected}>■ STOP</button>
  </footer>
  {#if modal}<dialog use:dialog oncancel={() => (modal = null)}>
      <div class="modal-icon">!</div>
      <h2>{modal.title}</h2>
      <p>{modal.body}</p>
      <label class="check"
        ><input type="checkbox" bind:checked={consent} />{modal.physical
          ? 'I confirm the stated physical bench conditions and approve this action.'
          : 'I understand and approve this action.'}</label
      >
      <div class="button-row">
        {#if connected}<button class="stop-button" aria-label="Emergency STOP" onclick={stop}
            >STOP</button
          >{/if}
        <button class="secondary" onclick={() => (modal = null)}>Cancel</button><button
          class="primary"
          disabled={!consent}
          onclick={accept}>Confirm & continue</button
        >
      </div>
    </dialog>{/if}
</div>
