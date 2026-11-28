<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    defaultConfig,
    waveform,
    filteredLogs,
    type Config,
    type View,
    type Port,
    type Profile,
    type Experiment,
  } from './models';
  import {
    newReview,
    retainEvidence,
    observationGuidance,
    compatiblePorts,
    friendlyError,
    operatingStatus,
    stepDescription,
    type Review,
    type WorkflowStep,
  } from './ux';
  import './style.css';
  import AcousticPanel from './AcousticPanel.svelte';
  import { hrbBattery, type Battery } from './acoustics';
  let acousticPanel: AcousticPanel | null = null;
  let view: View | null = null,
    ports: Port[] = [],
    target = '',
    allPorts = false,
    theme = localStorage.getItem('theme') || 'dark';
  let form: Config = { ...defaultConfig },
    review: Review = newReview(),
    name = localStorage.getItem('motor-profile-name') || 'My motor bench',
    percent = 0;
  let error = '',
    technicalError = '',
    notice = '',
    pending = false,
    polling = false,
    lastError = '',
    filter = '',
    errorsOnly = false,
    commandLine = '';
  let consent = false,
    powerDisconnected = false,
    modal: { title: string; body: string; physical: boolean; action: () => Promise<void> } | null =
      null;
  let health: { name: string; ready: boolean; detail: string; remediation: string }[] = [],
    selectedProfile = '',
    selectedGuide = 0,
    actual = '',
    beeps = '';
  let customName = 'My bench procedure',
    customSteps: Record<string, unknown>[] = [],
    stepType = 'wait',
    stepValue = 1000;
  $: workflow = view?.workflow;
  $: step = (workflow?.step || 'setup') as WorkflowStep;
  $: connected = !!view?.device.connected;
  $: simulated = !!view?.device.simulated;
  $: telemetry = view?.device.telemetry;
  $: candidates = compatiblePorts(ports, allPorts);
  $: state = telemetry?.state || 'Boot';
  $: enabled = connected && ['Ready', 'Running'].includes(state);
  $: busy = !!view?.job.busy;
  $: guide = view?.templates[selectedGuide];
  $: commandPercent = telemetry
    ? Math.max(
        0,
        Math.min(
          100,
          Math.round(
            ((telemetry.pulse_us -
              (telemetry.config.mode === 'Unidirectional'
                ? telemetry.config.min
                : telemetry.config.neutral)) /
              Math.max(
                1,
                telemetry.config.test_max -
                  (telemetry.config.mode === 'Unidirectional'
                    ? telemetry.config.min
                    : telemetry.config.neutral),
              )) *
              100,
          ),
        ),
      )
    : 0;
  $: entries = filteredLogs(view?.device.history || [], filter, errorsOnly);
  let loadedProfile = '',
    baseline: Config = { ...defaultConfig },
    lastDraft: Config = { ...defaultConfig };
  let inspection: { valid: boolean; issues: string[]; review?: Review | null } = {
      valid: false,
      issues: ['Checking configuration…'],
    },
    diagnostic = 'signal',
    simulationExtended = false;
  let inspectGeneration = 0;
  $: acknowledged = !!telemetry?.config.selected && equalConfig(form, telemetry.config);
  $: modified = !equalConfig(form, baseline);
  function equalConfig(a: Config, b: Config) {
    return Object.keys(a)
      .filter((k) => k !== 'selected')
      .every((k) => a[k as keyof Config] === b[k as keyof Config]);
  }
  async function inspect() {
    const generation = ++inspectGeneration;
    if (
      Object.values(form).some(
        (v) => typeof v === 'number' && (!Number.isFinite(v) || !Number.isInteger(v)),
      )
    ) {
      inspection = { valid: false, issues: ['Enter whole numbers in every numeric parameter.'] };
      return;
    }
    try {
      const result = await invoke<typeof inspection>('workflow_inspect', {
        config: form,
        simulationExtended,
        review,
      });
      if (generation === inspectGeneration) {
        inspection = result;
        if (result.review)
          review = {
            ...review,
            signal_verified: result.review.signal_verified,
            stop_verified: result.review.stop_verified,
            arming_verified: result.review.arming_verified,
          };
      }
    } catch (e) {
      if (generation === inspectGeneration)
        inspection = { valid: false, issues: [friendlyError(e)] };
    }
  }
  function populate(p: Profile) {
    form = { ...p.config };
    baseline = { ...form };
    lastDraft = { ...form };
    name = p.name;
    review = { ...newReview(), ...p.review, battery: p.review?.battery ?? p.battery ?? null };

    void inspect();
  }
  async function recordDiagnostic() {
    ++inspectGeneration;
    try {
      review = await call<Review>('workflow_record', { config: form, review, kind: diagnostic });
      notice = 'Diagnostic recorded. This is operator evidence, not a sensor measurement.';
    } catch {}
  }
  async function call<T = void>(method: string, args: Record<string, unknown> = {}): Promise<T> {
    try {
      return await invoke<T>(method, args);
    } catch (e) {
      technicalError = String(e);
      error = friendlyError(e);
      throw e;
    }
  }
  async function refresh() {
    if (polling) return;
    polling = true;
    try {
      view = await invoke<View>('snapshot');
      if (view.selected_profile && !loadedProfile && view.workflow.setup_complete) {
        const p = view.profiles.find((p) => p.name === view?.selected_profile);
        if (p) {
          loadedProfile = p.name;
          selectedProfile = String(view.profiles.indexOf(p));
          populate(p);
        }
      }
      if (view.workflow.setup_complete && notice === 'Checking the installed firmware…')
        notice = '';
      if (view.device.error && view.device.error !== lastError) {
        lastError = view.device.error;
        technicalError = lastError;
        error = friendlyError(lastError);
      }
    } catch (e) {
      technicalError = String(e);
      error =
        'The desktop connection is unavailable. Start the app with cargo xtask dev, then try again.';
    } finally {
      polling = false;
    }
  }
  async function scan() {
    try {
      ports = await call<Port[]>('ports');
      const likely = compatiblePorts(ports);
      if (likely.length === 1 && !connected && !target.startsWith('simulator'))
        target = likely[0].name;
    } catch {
      /* explanatory error already shown */
    }
  }
  onMount(() => {
    void refresh();
    void inspect();
    void scan();
    const poll = setInterval(() => void refresh(), 400);
    const scanTimer = setInterval(() => void scan(), 5000);
    const hidden = () => {
      if (document.hidden && connected) void invoke('emergency_stop').catch(() => {});
    };
    document.addEventListener('visibilitychange', hidden);
    return () => {
      clearInterval(poll);
      clearInterval(scanTimer);
      document.removeEventListener('visibilitychange', hidden);
    };
  });
  function dialog(node: HTMLDialogElement) {
    node.showModal();
    return {
      destroy() {
        node.close();
      },
    };
  }
  function ask(title: string, body: string, action: () => Promise<void>, physical = false) {
    consent = false;
    powerDisconnected = false;
    modal = { title, body, action, physical };
  }
  async function accept() {
    if (!modal || !consent || (modal.physical && !powerDisconnected)) return;
    const action = modal.action;
    modal = null;
    pending = true;
    try {
      await action();
      await refresh();
    } catch {
      /* error shown */
    } finally {
      pending = false;
    }
  }
  async function navigate(next: WorkflowStep) {
    try {
      if (step === 'run' && next !== 'run') percent = 0;
      await call('workflow_navigate', { step: next });
      notice = '';
      error = '';
      await refresh();
    } catch {}
  }
  async function stop() {
    modal = null;
    percent = 0;
    try {
      await call('emergency_stop');
      notice =
        'STOP requested. Physical rotation is not measured. Disconnect the battery to independently remove power.';
    } catch {}
    await refresh();
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      modal = null;
      if (connected) void stop();
    }
  }
  function connect() {
    if (!target) return;
    const action = async () => {
      await call('connect', { target, authorized: true });

      void inspect();
      notice = 'Checking the installed firmware…';
    };
    if (target.startsWith('simulator')) void action().catch(() => {});
    else
      ask(
        'Connect your controller',
        'Opening the USB connection can reset the board. Secure the unloaded motor and disconnect motor battery power before continuing.',
        action,
        true,
      );
  }
  function practice() {
    target = 'simulator';
    connect();
  }
  function install() {
    ask(
      'Install controller firmware',
      `Install the laboratory firmware on ${target}. The app will build it, install it, reconnect, and check compatibility. Motor control will remain disabled.`,
      async () => {
        await call('firmware_job', {
          request: {
            action: 'build_flash',
            port: target,
            authorized: true,
            physically_safe: true,
            image: null,
            expected_version: '0.2.0',
          },
        });
      },
      true,
    );
  }
  async function edit(settings = false) {
    if (settings) {
      review = retainEvidence(lastDraft, form, review);
      lastDraft = { ...form };
      void inspect();
    }
    if (workflow?.configure_complete) await call('workflow_edit');
  }
  async function apply() {
    pending = true;
    try {
      await call(simulationExtended && simulated ? 'workflow_simulation_apply' : 'workflow_apply', {
        config: form,
      });

      notice = 'Settings accepted. Motor control is still disabled.';
      await refresh();
    } catch {
    } finally {
      pending = false;
    }
  }
  async function save(draft = false) {
    pending = true;
    try {
      await call(draft ? 'workflow_draft' : 'workflow_save', { name, config: form, review });
      baseline = { ...form };
      loadedProfile = name;

      localStorage.setItem('motor-profile-name', name);
      notice = draft
        ? 'Draft saved. Run remains locked until diagnostics are complete.'
        : simulated
          ? 'Practice profile saved. This does not verify physical hardware.'
          : 'Profile saved for this controller and these reviewed settings.';
      await refresh();
      selectedProfile = String(view?.profiles.findIndex((p) => p.name === name) ?? -1);
    } catch {
    } finally {
      pending = false;
    }
  }
  async function loadProfile() {
    const p = view?.profiles[Number(selectedProfile)];
    if (!p) return;
    try {
      const selected = await call<Profile>('workflow_select', { name: p.name });
      populate(selected);
      loadedProfile = p.name;
      notice = 'Saved settings loaded. Apply the draft; only applicable evidence can qualify Run.';
      await refresh();
    } catch {}
  }
  async function control(type: string, extra: Record<string, unknown> = {}, authorized = false) {
    try {
      await call('workflow_control', { action: { type, ...extra }, authorized });
      await refresh();
    } catch {}
  }
  function enable() {
    ask(
      simulated ? 'Enable practice controls' : 'Enable motor control',
      'This starts the configured ESC startup signal and may move a motor. Confirm this is the same ESC, motor and wiring as the saved verification. Secure the unloaded motor, remove the propeller, and keep the physical battery disconnect accessible. You must separately confirm observed ESC arming before setting a command.',
      async () => control('enable', {}, true),
    );
  }
  function confirmArmed() {
    ask(
      simulated ? 'Confirm simulated arming' : 'Confirm physically observed ESC arming',
      'Confirm only if you observed the expected ESC arming response. Elapsed time, silence, or a software indicator does not prove physical arming.',
      async () => control('confirm_armed', {}, true),
    );
  }
  function sendCommand() {
    ask(
      simulated ? 'Apply practice command' : 'Apply motor command',
      `Request ${percent}% of the reviewed restricted test range. This is a command, not measured motor speed. It does not extend the existing limits.`,
      async () => control('set_command', { percent }, true),
    );
  }
  function download(filename: string, text: string, csv = false) {
    const url = URL.createObjectURL(
      new Blob([text], { type: csv ? 'text/csv' : 'application/json' }),
    );
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
  }
  async function exportLogs(csv = false) {
    try {
      download(
        csv ? 'motor-bench.csv' : 'motor-bench.json',
        await call<string>('export_logs', { csv }),
        csv,
      );
    } catch {}
  }
  async function exportDiagnostics() {
    try {
      const report = JSON.parse(await call<string>('export_logs', { csv: false }));
      download(
        'motor-diagnostics.json',
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            signal_values:
              'Firmware-reported commands and calculated timing; not physical measurements',
            draft: form,
            effective_draft_arming_us:
              form.arming_pulse ?? (form.mode === 'Unidirectional' ? form.min : form.neutral),
            operator_observation: {
              captured_at: new Date().toISOString(),
              observation: review.observation,
              notes: review.observations,
              source: 'operator; not sensor data',
            },
            report,
          },
          null,
          2,
        ),
      );
    } catch {}
  }
  async function importProfile(event: Event) {
    const file = (event.target as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      const p = JSON.parse(await file.text()) as Profile;
      await call('save_profile', { profile: p });
      await refresh();
      notice = 'Profile imported as a new revision. Select it to review the settings.';
    } catch {
      error =
        'That profile could not be imported. Select a valid laboratory profile file; see Diagnostics for details.';
    }
  }
  function runGuide(e: Experiment) {
    ask(
      'Review bench procedure',
      `${e.name}\n${e.objective}\n\n${e.preconditions.join('\n')}\n\n${e.steps.map((s, i) => `${i + 1}. ${stepDescription(s)}`).join('\n')}\n\n${e.expected}\n\nNo step proves physical arming. Calibration has another separate authorization.`,
      async () => {
        await call('start_experiment', { experiment: e, authorized: true });
      },
    );
  }
  function addStep() {
    const s: Record<string, unknown> = { type: stepType };
    if (stepType === 'wait') s.ms = stepValue;
    if (stepType === 'set_pulse') s.us = stepValue;
    if (stepType === 'ramp') {
      s.target_us = stepValue;
      s.duration_ms = form.ramp_duration_ms;
    }
    if (stepType === 'confirm_armed') {
      s.type = 'confirm';
      s.confirm_armed = true;
      s.prompt = 'Confirm only after physically observing ESC arming; elapsed time is not proof.';
    }
    if (stepType === 'confirm' || stepType === 'observe')
      s.prompt = 'Record your observation before continuing.';
    customSteps = [...customSteps, s];
  }
  async function saveProcedure() {
    try {
      const experiment = {
        name: customName,
        objective: 'Operator-designed unloaded bench diagnostic',
        preconditions: ['Review the full procedure and secure unloaded mechanics.'],
        expected: 'Record observations; no behavior is assumed.',
        steps: [{ type: 'configure', config: form }, ...customSteps],
      };
      await call('save_experiment', { experiment });
      notice = 'Diagnostic procedure saved.';
      await refresh();
    } catch {}
  }
  async function resume() {
    const action = async () => {
      await call('resume_experiment', { actual, beeps, authorized: true });
      actual = '';
      beeps = '';
    };
    if (view?.device.experiment.confirm_armed || view?.device.experiment.calibration)
      ask(
        view.device.experiment.calibration
          ? 'Authorize high-throttle calibration'
          : 'Confirm observed arming',
        view.device.experiment.waiting || '',
        action,
      );
    else
      try {
        await action();
      } catch {}
  }
</script>

<svelte:window onkeydown={key} />
<div class="app" data-theme={theme} data-step={step}>
  <header class="topbar">
    <button class="brand" onclick={() => void navigate('setup')} aria-label="Nathan home"
      ><span class="brand-mark">N<span>↗</span></span><span
        >NATHAN<small>ROCKET ENGINE LABORATORY</small></span
      ></button
    >
    <div class="top-actions">
      <button
        class="theme-button"
        onclick={() => {
          theme = theme === 'dark' ? 'light' : 'dark';
          localStorage.setItem('theme', theme);
        }}
        aria-label="Toggle color theme">◐</button
      ><button class="stop-button" onclick={stop}>■ STOP <kbd>Esc</kbd></button>
    </div>
  </header>
  <nav class="steps" aria-label="Setup workflow">
    {#each [{ key: 'setup', label: 'Setup', hint: 'Connect your controller' }, { key: 'configure', label: 'Configure', hint: 'Prepare your motor bench' }, { key: 'run', label: 'Run', hint: 'Control with confidence' }] as item, i}<button
        class:current={step === item.key}
        class:complete={i === 0
          ? workflow?.setup_complete
          : i === 1
            ? workflow?.configure_complete
            : false}
        aria-current={step === item.key ? 'step' : undefined}
        disabled={(i === 1 && !workflow?.setup_complete) ||
          (i === 2 && !workflow?.configure_complete)}
        onclick={() => void navigate(item.key as WorkflowStep)}
        ><span class="step-number">{i + 1}</span><span
          ><b>{item.label}</b><small>{item.hint}</small></span
        ></button
      >{/each}
  </nav>
  <main>
    {#if simulated}<div class="practice-banner">
        <span>◌</span><b>Practice mode</b><span
          >No hardware is connected. Simulated results do not verify a physical motor.</span
        >
      </div>{/if}
    {#if error}<div class="message error" role="alert">
        <div>
          <b>Something needs attention</b>
          <p>{error}</p>
        </div>
        <button onclick={() => (error = '')} aria-label="Dismiss error">×</button>
      </div>{/if}
    {#if notice}<div class="message notice" role="status">
        <p>{notice}</p>
        <button onclick={() => (notice = '')} aria-label="Dismiss message">×</button>
      </div>{/if}
    {#if step === 'setup'}
      <div class="intro">
        <div class="eyebrow">STEP 1 OF 3</div>
        <h1>Let’s connect your controller.</h1>
        <p>
          Plug the ESP32 into your computer with a USB data cable.<br />Leave the motor’s battery
          disconnected for now.
        </p>
      </div>
      <div class="setup-layout">
        <div
          class="connection-art"
          aria-label="ESP32 controller connected to a laptop over USB"
          role="img"
        >
          <svg viewBox="0 0 470 330"
            ><defs
              ><linearGradient id="board" x2="1" y2="1"
                ><stop stop-color="#247f6b" /><stop
                  offset="1"
                  stop-color="#154b43"
                /></linearGradient
              ></defs
            ><ellipse cx="244" cy="281" rx="159" ry="15" fill="currentColor" opacity=".04" /><path
              d="M39 103h91v61H39z"
              rx="7"
              fill="none"
              stroke="currentColor"
              stroke-width="3"
              opacity=".35"
            /><path
              d="M28 175h113M77 165v10"
              fill="none"
              stroke="currentColor"
              stroke-width="3"
              opacity=".35"
            /><path
              d="M130 135h35q15 0 15 18v49q0 19 25 19h24"
              fill="none"
              stroke="var(--accent)"
              stroke-width="5"
              stroke-linecap="round"
            /><rect
              x="226"
              y="58"
              width="139"
              height="204"
              rx="12"
              fill="url(#board)"
              stroke="#4da88f"
              stroke-width="2"
            /><rect x="239" y="77" width="111" height="115" rx="5" fill="#b3c3bf" /><rect
              x="250"
              y="91"
              width="89"
              height="88"
              rx="3"
              fill="#485658"
            /><path
              d="M260 108h67M260 116h40M260 145h57M260 153h67"
              stroke="#a7bab4"
              stroke-width="2"
              opacity=".5"
            /><rect
              x="274"
              y="220"
              width="42"
              height="35"
              rx="5"
              fill="#a7bab4"
              stroke="#d3e1d9"
            /><rect
              x="280"
              y="233"
              width="30"
              height="11"
              rx="2"
              fill="#354545"
            />{#each Array(10) as _, i}<path
                d={`M217 ${82 + i * 16}h10M365 ${82 + i * 16}h10`}
                stroke="#a9b4a0"
                stroke-width="5"
              />{/each}<circle
              cx="249"
              cy="210"
              r="4"
              fill={connected ? '#76ebbd' : '#687d72'}
            /><text
              x="300"
              y="290"
              text-anchor="middle"
              fill="currentColor"
              font-size="11"
              font-family="sans-serif"
              opacity=".6">ESP32 · USB-powered controller</text
            ></svg
          >
          <p>
            Motor battery stays disconnected<br /><span
              >during connection and firmware installation.</span
            >
          </p>
        </div>
        <section class="setup-actions" aria-label="Controller setup">
          <div class="section-title">
            <h2>Your controller</h2>
            <button class="text-button" onclick={scan}>↻ Refresh</button>
          </div>
          {#if candidates.length}<label
              >ESP32 device<select bind:value={target} disabled={connected || busy}
                >{#each candidates as p}<option value={p.name}>{p.label} — {p.name}</option
                  >{/each}</select
              ></label
            >{:else if !target.startsWith('simulator')}<p class="no-device">
              No ESP32 USB adapter found yet. Connect the USB cable, then Refresh.
            </p>{/if}
          <dl class="setup-status">
            <div>
              <dt>Connection</dt>
              <dd>
                <i class:online={connected}></i>{connected
                  ? 'Connected'
                  : view?.device.connecting
                    ? 'Connecting…'
                    : 'Not connected'}
              </dd>
            </div>
            <div>
              <dt>Firmware</dt>
              <dd>
                {workflow?.setup_complete
                  ? 'Compatible and ready'
                  : busy
                    ? view?.job.phase
                    : 'Not checked yet'}
              </dd>
            </div>
          </dl>
          {#if busy}<div class="install-progress" role="status">
              <span class="spinner"></span><b
                >{view?.job.phase || 'Checking development environment'}</b
              >
              <p>Keep USB connected. Motor control remains disabled.</p>
              <button class="text-button" onclick={() => void call('cancel_job')}
                >Cancel installation</button
              >
            </div>{:else if view?.job.status.startsWith('Failed')}<p class="failure">
              Installation could not finish. Check the USB cable and open troubleshooting below,
              then try again.
            </p>{/if}
          {#if workflow?.setup_complete}<button
              class="primary wide"
              onclick={() => void navigate('configure')}
              >Continue to Configure <span aria-hidden="true">→</span></button
            >
            <p class="next-hint">
              {simulated
                ? 'Practice firmware is ready. No installation needed.'
                : 'Compatible firmware is already installed. No need to flash again.'}
            </p>{:else}<button
              class="primary wide"
              disabled={!target || target.startsWith('simulator') || busy || pending}
              onclick={install}>Build & Flash <span aria-hidden="true">→</span></button
            ><button class="secondary wide" disabled={!target || busy || pending} onclick={connect}
              >Check installed firmware</button
            >{/if}
          {#if !connected}<button class="practice-link" onclick={practice}
              >No controller handy? Try practice mode →</button
            >{/if}
          <details class="disclosure">
            <summary>Other devices & connection options</summary><label class="check"
              ><input type="checkbox" bind:checked={allPorts} />Show other serial ports</label
            ><label>Manual device path<input bind:value={target} /></label><button
              class="secondary"
              disabled={busy}
              onclick={() => void call('disconnect').then(refresh)}>Disconnect</button
            ><label
              >Practice scenario<select bind:value={target}
                ><option value="simulator">Normal practice controller</option><option
                  value="simulator-mismatch">Incompatible firmware</option
                ><option value="simulator-errors">Command error simulation</option></select
              ></label
            ><button class="secondary" onclick={connect}>Connect selected scenario</button>
          </details>
        </section>
      </div>
      <details class="disclosure troubleshooting">
        <summary>Having trouble? Setup troubleshooting</summary>
        <p>
          Use a data-capable USB cable and close other serial monitors. If installation cannot
          connect: with motor battery disconnected, hold BOOT, tap EN, start installation, then
          release BOOT when it connects.
        </p>
        <button
          class="secondary"
          onclick={async () => {
            health = await call('doctor');
          }}>Check development environment</button
        >{#each health as h}<div class="health">
            <b>{h.ready ? '✓' : '!'} {h.name}</b><span>{h.ready ? 'Ready' : h.remediation}</span>
          </div>{/each}
        <details>
          <summary>Show details</summary>
          <pre>{view?.job.logs.join('\n') ||
              'Build details appear here when you install firmware.'}</pre>
        </details>
      </details>
    {:else if step === 'configure'}
      <div class="intro compact-intro">
        <div class="eyebrow">STEP 2 OF 3</div>
        <h1>Make it your motor bench.</h1>
        <p>
          Edit settings, inspect the signal and record what you observe. Nothing runs automatically.
        </p>
      </div>
      <div class="configure-tools">
        <button class="primary" onclick={() => void acousticPanel?.openSmart()}
          >Smart Configure</button
        ><button class="secondary" onclick={() => acousticPanel?.openListening()}
          >Listen to your ESC</button
        >
      </div>
      <div class="saved-picker">
        <label
          >Selected ESC profile<select bind:value={selectedProfile} onchange={loadProfile}
            ><option value="">New configuration</option>{#each view?.profiles || [] as p, i}<option
                value={String(i)}>{p.name}{p.review?.simulated ? ' · simulation' : ''}</option
              >{/each}</select
          ></label
        ><label>Profile name<input bind:value={name} /></label><button
          class="text-button"
          onclick={() => {
            name = `${name} copy`;
            selectedProfile = '';
          }}>Save as new</button
        >
      </div>
      <details class="battery-info">
        <summary>Battery information · entered specifications, not measurements</summary><button
          class="text-button"
          onclick={() => {
            review.battery = hrbBattery();
            void edit();
          }}>Use HRB 6000mAh 3S label specifications</button
        ><button
          class="text-button"
          onclick={() => {
            review.battery = null;
            void edit();
          }}>Clear battery information</button
        >{#if review.battery}<div class="parameter-grid">
            <label
              >Battery manufacturer<input
                bind:value={review.battery.manufacturer}
                oninput={() => void edit()}
              /></label
            ><label
              >Chemistry<input
                bind:value={review.battery.chemistry}
                oninput={() => void edit()}
              /></label
            >{#each [{ key: 'cells', label: 'Cells · S' }, { key: 'nominal_v', label: 'Nominal voltage · V' }, { key: 'full_v', label: 'Fully charged voltage · V' }, { key: 'capacity_mah', label: 'Capacity · mAh' }, { key: 'advertised_c', label: 'Advertised discharge · C' }] as field}<label
                >{field.label}<input
                  type="number"
                  step="any"
                  value={review.battery[field.key as keyof Battery] as number}
                  oninput={(e) => {
                    review.battery = {
                      ...review.battery!,
                      [field.key]: Number(e.currentTarget.value),
                    };
                    void edit();
                  }}
                /></label
              >{/each}
          </div>
          <p class="hint">
            Label specifications only. Actual voltage, current, compatibility and battery health are
            not measured or inferred from 50C.
          </p>{/if}
      </details>
      <div class="configuration-workspace">
        <section class="parameter-panel">
          <div class="panel-heading">
            <h2>Controller parameters</h2>
            <span class="badge"
              >{modified
                ? 'User-entered draft'
                : selectedProfile === ''
                  ? 'Experimental assumptions'
                  : 'Saved settings'}</span
            >
          </div>
          <p class="configuration-purpose">
            <b>Settings define startup and safety bounds — they are not throttle commands.</b> To request
            motion, use Run after verification and explicit arming. Do not raise the stop or limits to
            diagnose twitching.
          </p>
          <details class="pulse-help">
            <summary>What do these pulse values mean?</summary>
            <dl>
              <dt>Stop pulse</dt>
              <dd>
                Unidirectional idle/stop hypothesis (default 1000 µs). Changing it also changes
                startup when no arming override is set.
              </dd>
              <dt>Neutral pulse</dt>
              <dd>
                Bidirectional idle hypothesis (default 1500 µs); not a forward throttle command.
              </dd>
              <dt>Arming pulse</dt>
              <dd>
                The startup request sent only after ARM. Blank uses the mode’s stop/neutral. Dwell
                alone never proves arming.
              </dd>
              <dt>Configured limits</dt>
              <dd>
                Minimum/maximum define the configured envelope; restricted bounds limit permitted
                test commands. They do not command the motor or establish the ESC’s physical limits.
              </dd>
              <dt>Live throttle command</dt>
              <dd>
                The pulse explicitly requested in Run after enabling and confirming arming. Signal
                OFF means no PWM output, regardless of the stored pulse value.
              </dd>
            </dl>
          </details>
          <p class="hint">
            WANGCL defaults are experimental assumptions. The 1000–1100 µs range is a software
            restriction, not the ESC’s physical operating range.
          </p>
          <div class="parameter-grid">
            <label title="Standard PWM interpretation. Change only while disabled."
              >Operating mode<select
                aria-label="Operating mode"
                bind:value={form.mode}
                onchange={() => void edit(true)}
                ><option>Unidirectional</option><option>Bidirectional</option></select
              ><span class="ack-value"
                >ESP32: {connected && telemetry ? telemetry.config.mode : 'unavailable'}</span
              ></label
            >
            {#each [{ key: 'frequency', label: 'Signal frequency · Hz', help: 'Firmware accepts 40–400 Hz; verify actual LEDC timing.' }, { key: 'min', label: form.mode === 'Unidirectional' ? 'Stop / minimum · µs' : 'Minimum pulse · µs', help: 'Configured lower pulse limit; not a measured ESC limit.' }, { key: 'neutral', label: 'Neutral pulse · µs', help: 'Bidirectional stop hypothesis; must lie between minimum and maximum.' }, { key: 'max', label: 'Maximum pulse · µs', help: 'Configured pulse ceiling, not permission to test full throttle.' }, { key: 'test_min', label: 'Restricted minimum · µs', help: 'Software safety bound. Must contain stop or neutral.' }, { key: 'test_max', label: 'Restricted maximum · µs', help: 'Physical workspace retains conservative firmware restrictions.' }, { key: 'arming_duration_ms', label: 'Arming dwell · ms', help: 'Waiting does not prove physical arming. 100–60000 ms.' }, { key: 'ramp_duration_ms', label: 'Ramp duration · ms', help: 'Default for deliberate bounded ramps. 1–60000 ms.' }, { key: 'ramp_step_us', label: 'Ramp step · µs', help: 'Maximum pulse step, 1–100 µs.' }, { key: 'heartbeat_ms', label: 'Heartbeat timeout · ms', help: 'Communications loss safe-stops and disarms. 500–60000 ms.' }] as field}
              <label title={field.help}
                >{field.label}<input
                  type="number"
                  aria-label={field.label}
                  step="1"
                  value={form[field.key as keyof Config] as number}
                  oninput={(e) => {
                    form = {
                      ...form,
                      [field.key]:
                        e.currentTarget.value === '' ? NaN : Number(e.currentTarget.value),
                    };
                    void edit(true);
                  }}
                /><span
                  class="ack-value"
                  class:changed={connected &&
                    telemetry &&
                    form[field.key as keyof Config] !== telemetry.config[field.key as keyof Config]}
                  >ESP32: {connected && telemetry
                    ? telemetry.config[field.key as keyof Config]
                    : 'unavailable'}
                  {connected && telemetry
                    ? field.key === 'frequency'
                      ? 'Hz'
                      : field.key.endsWith('_ms')
                        ? 'ms'
                        : 'µs'
                    : ''}</span
                ></label
              >
            {/each}
            <label title="Leave blank to use stop / neutral."
              >Arming pulse · µs<input
                aria-label="Arming pulse · µs"
                type="number"
                value={form.arming_pulse ?? ''}
                oninput={(e) => {
                  form = {
                    ...form,
                    arming_pulse:
                      e.currentTarget.value === '' ? null : Number(e.currentTarget.value),
                  };
                  void edit(true);
                }}
                placeholder="Blank = automatic"
              /><span class="ack-value"
                >ESP32: {connected && telemetry
                  ? (telemetry.config.arming_pulse ??
                    (telemetry.config.mode === 'Unidirectional'
                      ? telemetry.config.min
                      : telemetry.config.neutral))
                  : 'unavailable'}
                {connected && telemetry ? 'µs effective' : ''}</span
              ></label
            >
          </div>
          <p class="effective-arming">
            Effective draft arming pulse: <b
              >{form.arming_pulse ?? (form.mode === 'Unidirectional' ? form.min : form.neutral)} µs</b
            >
            · {form.arming_pulse === null ? 'inherited from stop / neutral' : 'explicit override'}.
            Applying settings does not send this pulse.
          </p>
          {#if form.test_min === form.test_max}<p class="range-warning" role="alert">
              <b>Restricted minimum and maximum are identical ({form.test_min} µs).</b> There is no
              adjustable test range. This does not request {form.test_min} µs. Check the stop/neutral
              and restore defaults before diagnosing motion.
            </p>{/if}
          <p class="hint">
            ESP32 values beside the draft are the latest configuration reported by the controller,
            not measurements. {connected && telemetry
              ? telemetry.config.selected
                ? 'A configuration has been explicitly acknowledged.'
                : 'Boot defaults reported; no configuration applied yet.'
              : 'Controller unavailable; no current acknowledgement.'}
          </p>
          <div class:invalid={!inspection.valid} class="validation-status" role="status">
            <b>{inspection.valid ? 'Draft supported' : 'Draft needs attention'}</b
            >{#each inspection.issues as issue}<p>{friendlyError(issue)}</p>{/each}<span
              >{acknowledged
                ? 'ESP32 acknowledged these settings'
                : 'Draft not acknowledged by ESP32'} · {workflow?.configure_complete && acknowledged
                ? simulated
                  ? 'Practice review saved'
                  : 'Verified profile'
                : 'Verification incomplete'}</span
            >
          </div>
          {#if simulated}<label class="check"
              ><input
                type="checkbox"
                bind:checked={simulationExtended}
                onchange={() => void inspect()}
              />Allow broader simulation ranges (never physical)</label
            >{/if}
          {#if telemetry?.signal || state !== 'Disarmed'}<button
              class="secondary"
              onclick={() => void control('disable')}>Disable control before applying</button
            >{/if}
          <div class="button-row">
            <button
              class="primary"
              disabled={pending ||
                !inspection.valid ||
                !connected ||
                !!telemetry?.signal ||
                state !== 'Disarmed'}
              onclick={apply}>Apply supported settings</button
            ><button
              class="text-button"
              onclick={() => {
                form = { ...(telemetry?.config || baseline) };
                void edit(true);
              }}>Undo changes</button
            >
          </div>
          <div class="button-row">
            <button
              class="text-button"
              onclick={() => {
                form = { ...baseline };
                void edit(true);
              }}>Restore saved settings</button
            ><button
              class="text-button"
              onclick={() => {
                form = { ...defaultConfig };
                void edit(true);
              }}>Restore Defaults</button
            >
          </div>
        </section>
        <section class="parameter-panel diagnostics-panel" oninput={() => void edit()}>
          <h2>Guided diagnostics</h2>
          <div class="parameter-grid">
            <label>ESC model<input bind:value={review.esc_model} /></label><label
              >Evidence source<select bind:value={review.source}
                ><option value="assumption">Experimental assumption</option><option
                  value="manufacturer">Manufacturer documentation</option
                ><option value="bench">Physical bench record</option></select
              ></label
            >
          </div>
          <label
            >Diagnostic task<select bind:value={diagnostic}
              ><option value="signal">Inspect signal timing & voltage</option><option value="stop"
                >Verify stop / neutral</option
              ><option value="arming">Observe arming response</option></select
            ></label
          >
          <p class="hint">
            {diagnostic === 'signal'
              ? 'Use a logic analyser to verify frequency, pulse width and voltage acceptance; USB telemetry only reports commands.'
              : diagnostic === 'stop'
                ? 'Use reliable instructions and deliberate unloaded bench testing to establish stop / neutral. Keep a battery disconnect accessible.'
                : 'Record the actual ESC startup response. A timed wait or a successful command is not proof of arming.'}
          </p>
          <label
            >Motor observation<select bind:value={review.observation}
              ><option value="nothing">Nothing happens</option><option value="beeps"
                >ESC / motor beeps</option
              ><option value="twitching">Motor twitches</option><option value="smooth"
                >Motor rotates smoothly</option
              ><option value="stopped">Motor stops unexpectedly</option><option value="other"
                >Other unexpected behaviour</option
              ></select
            ></label
          >
          <p class="context-guidance">{observationGuidance(review.observation)}</p>
          {#if review.observation === 'twitching'}<aside class="twitch-guide">
              <h3>Motor twitches but does not rotate</h3>
              <p>
                Request STOP and disconnect battery power before inspecting connections. Do not
                increase throttle or change the stop / restricted limits as a workaround.
              </p>
              <ul>
                <li>
                  <b>Motor phases:</b> inspect all three phase connections for loose plugs, broken leads
                  or shorts. Follow the motor/ESC wiring instructions.
                </li>
                <li>
                  <b>Battery compatibility:</b> compare battery voltage, cell count and supply capability
                  with the ESC and motor ratings. Check charge and connectors; do not infer compatibility
                  from “40 A”.
                </li>
                <li>
                  <b>Signal integrity:</b> check GPIO25, common ground and undamaged wiring. Verify pulse
                  timing, frequency and 3.3 V acceptance with suitable instruments; keep BEC +5 V insulated.
                </li>
                <li>
                  <b>Arming status:</b> inspect firmware status and actual ESC startup tones. An ACK or
                  elapsed dwell does not prove physical arming.
                </li>
                <li>
                  <b>ESC documentation:</b> obtain instructions for the exact model, including motor compatibility,
                  startup, timing and beep codes. WANGCL defaults remain unverified hypotheses.
                </li>
                <li>
                  <b>Mechanical clearance:</b> with battery power disconnected, inspect the unloaded motor
                  for obstruction or binding.
                </li>
              </ul>
            </aside>{/if}
          <details class="signal-diagnostics">
            <summary>Commanded PWM & diagnostic logs</summary>
            <p class="hint">
              Firmware-reported commands and calculated timing — not physically measured. {connected
                ? ''
                : 'Disconnected: retained readings may be stale.'}
            </p>
            <dl class="summary-list">
              <div>
                <dt>Output</dt>
                <dd>
                  {connected && telemetry?.signal
                    ? 'Signal ON'
                    : connected
                      ? 'Signal OFF — no PWM emitted'
                      : 'Unknown — controller disconnected'}
                </dd>
              </div>
              <div>
                <dt>Commanded frequency</dt>
                <dd>{telemetry?.config.frequency ?? '—'} Hz</dd>
              </div>
              <div>
                <dt>Commanded pulse width</dt>
                <dd>
                  {telemetry?.pulse_us ?? '—'} µs {telemetry && !telemetry.signal
                    ? '(stored request; output OFF)'
                    : ''}
                </dd>
              </div>
              <div>
                <dt>Calculated duty cycle</dt>
                <dd>
                  {telemetry ? telemetry.duty_percent.toFixed(3) : '—'}% · {telemetry?.duty_counts ??
                    '—'} LEDC counts {telemetry && !telemetry.signal ? '(not emitted)' : ''}
                </dd>
              </div>
              <div>
                <dt>Firmware state</dt>
                <dd>{telemetry?.state ?? 'Unavailable'}</dd>
              </div>
              <div>
                <dt>Device timestamp</dt>
                <dd>{telemetry?.timestamp_ms ?? '—'} ms since boot</dd>
              </div>
              <div>
                <dt>Physical measurements</dt>
                <dd>None — verify with a logic analyser; no motor speed sensor.</dd>
              </div>
            </dl>
            <button class="secondary" onclick={exportDiagnostics}>Export Diagnostics</button>
            <pre class="log-output">{entries
                .slice(-30)
                .map(
                  (l) => `${new Date(l.timestamp_ms).toISOString()} [${l.category}] ${l.message}`,
                )
                .join('\n') || 'No diagnostic messages yet.'}</pre>
          </details>
          <label
            >Observations<textarea
              rows="2"
              bind:value={review.observations}
              placeholder={simulated
                ? 'Simulation observations only; no physical evidence.'
                : 'What happened, how was it checked, and at which command?'}
            ></textarea></label
          >
          <label
            >Document / bench reference<input
              bind:value={review.reference}
              placeholder="Dated measurement record or manual page"
            /></label
          >
          <div class="parameter-grid">
            <label
              >Diagnostic result<select bind:value={review.outcome}
                ><option value="inconclusive">Inconclusive</option><option value="pass"
                  >Pass — evidence recorded</option
                ><option value="fail">Failed — do not run</option></select
              ></label
            ><button
              class="secondary"
              disabled={!acknowledged || pending}
              onclick={recordDiagnostic}>Record diagnostic result</button
            >
          </div>
          <p class="hint">
            Signal {review.signal_verified ? '✓' : 'needs verification'} · Stop {review.stop_verified
              ? '✓'
              : 'needs verification'} · Arming {review.arming_verified
              ? '✓'
              : 'needs verification'}{simulated ? ' · SIMULATION ONLY' : ' · operator attestations'}
          </p>
          <label class="check"
            ><input type="checkbox" bind:checked={review.wiring_checked} />Unloaded motor secured;
            wiring checked; battery disconnect accessible.</label
          >
          <details>
            <summary>Inspect command, acknowledgement & evidence</summary>
            <p class="hint">
              Last modified: {view?.profiles.find((p) => p.name === name)?.modified_ms
                ? new Date(
                    view.profiles.find((p) => p.name === name)!.modified_ms!,
                  ).toLocaleString()
                : 'Not saved'} · Last validated: {view?.profiles.find((p) => p.name === name)
                ?.validated_ms
                ? new Date(
                    view.profiles.find((p) => p.name === name)!.validated_ms!,
                  ).toLocaleString()
                : 'Not yet'}
            </p>
            <dl class="summary-list">
              <div>
                <dt>Commanded signal</dt>
                <dd>
                  {telemetry?.signal
                    ? `${telemetry.pulse_us} µs at ${telemetry.config.frequency} Hz`
                    : 'Signal disabled'}
                </dd>
              </div>
              <div>
                <dt>Last acknowledgement</dt>
                <dd>{view?.device.last_ack ?? 'None'}</dd>
              </div>
              <div>
                <dt>Device status</dt>
                <dd>{operatingStatus(telemetry, connected)}</dd>
              </div>
            </dl>
            {#each review.records || [] as record}<p class="hint">
                {record.kind} · {new Date(record.timestamp_ms).toLocaleString()} · {record.simulated
                  ? 'simulation'
                  : 'operator evidence'} · {record.notes}
              </p>{/each}
          </details>
        </section>
      </div>
      <div class="configuration-actions">
        <button
          class="secondary"
          disabled={pending || !inspection.valid}
          onclick={() => void save(true)}>Save draft</button
        ><button
          class="primary"
          disabled={pending || !inspection.valid || !acknowledged}
          onclick={() => void save()}>Save configuration</button
        ><button
          class="primary"
          disabled={!workflow?.configure_complete || !acknowledged || modified}
          onclick={() => void navigate('run')}
          >Continue to Run <span aria-hidden="true">→</span></button
        >
      </div>
      {#if workflow?.issues.length}<p class="hint">{workflow.issues.join(' ')}</p>{/if}
      <AcousticPanel
        bind:this={acousticPanel}
        {simulated}
        battery={review.battery}
        escModel={review.esc_model}
        behaviour={review.observation}
        notes={review.observations}
        onDraft={(draft) => {
          form = { ...draft };
          void edit(true);
          notice =
            'Smart Configure suggestion copied into the draft. Review it; nothing was applied or armed.';
          window.scrollTo({ top: 0, behavior: 'smooth' });
        }}
      />
      <details class="disclosure advanced">
        <summary>Advanced diagnostics & profile files</summary>
        <p class="hint">
          GPIO25 · hardware LEDC · {view?.device.device?.resolution_bits || 16}-bit. These
          diagnostic tools retain firmware restrictions.
        </p>
        <div class="button-row">
          <button
            class="text-button"
            onclick={() =>
              download(
                'motor-profile.json',
                JSON.stringify(
                  {
                    name,
                    config: form,
                    review,
                    verified: [],
                    unverified: ['Imported evidence requires compatibility checks'],
                    notes: review.observations,
                  },
                  null,
                  2,
                ),
              )}>Export profile</button
          ><label class="file-button"
            >Import profile<input type="file" accept=".json" onchange={importProfile} /></label
          >
        </div>
        <details class="disclosure">
          <summary>Unloaded bench diagnostic tools</summary>
          <p>
            Use simulation first. Physical diagnostics retain all firmware restrictions and require
            deliberate authorization. Nothing runs automatically.
          </p>
          <label
            >Guided procedure<select bind:value={selectedGuide}
              >{#each view?.templates || [] as e, i}<option value={i}>{e.name}</option
                >{/each}</select
            ></label
          >{#if guide}<p>{guide.objective}</p>
            <ol>
              {#each guide.steps as s}<li>{stepDescription(s)}</li>{/each}
            </ol>
            <button
              class="secondary"
              disabled={!connected || (!simulated && !workflow?.run_available)}
              onclick={() => guide && runGuide(guide)}>Review & start diagnostic</button
            >{/if}{#if view?.device.experiment.waiting}<p class="attention">
              {view.device.experiment.waiting}
            </p>
            <label>Observation<input bind:value={actual} /></label><label
              >Beep pattern<input bind:value={beeps} /></label
            ><button class="secondary" onclick={resume}>Review & continue</button>{/if}
          <details>
            <summary>Build a reusable diagnostic procedure</summary><label
              >Procedure name<input bind:value={customName} /></label
            >
            <div class="button-row">
              <select bind:value={stepType} aria-label="Diagnostic step"
                ><option value="enable_pwm">Begin startup signal</option><option value="disable_pwm"
                  >Disable signal</option
                ><option value="confirm_armed">Confirm observed arming</option><option value="wait"
                  >Wait</option
                ><option value="set_pulse">Restricted pulse</option><option value="ramp"
                  >Bounded ramp</option
                ><option value="confirm">Operator confirmation</option><option value="observe"
                  >Record observation</option
                ><option value="stop">Stop</option><option value="disarm">Disarm</option></select
              ><input
                type="number"
                bind:value={stepValue}
                aria-label="Step value in milliseconds or microseconds"
              /><button class="secondary" onclick={addStep}>Add step</button>
            </div>
            <ol>
              {#each customSteps as s, i}<li>
                  {stepDescription(s)}
                  <button
                    class="text-button"
                    onclick={() => (customSteps = customSteps.filter((_, j) => j !== i))}
                    >Remove</button
                  >
                </li>{/each}
            </ol>
            <button class="secondary" onclick={saveProcedure}>Validate & save procedure</button>
          </details>
          {#each view?.experiments || [] as e}<button
              class="text-button"
              disabled={!simulated && !workflow?.run_available}
              onclick={() => runGuide(e)}>Review saved procedure: {e.name}</button
            >{/each}
        </details>
      </details>
    {:else}
      <div class="intro run-intro">
        <div class="eyebrow">STEP 3 OF 3</div>
        <h1>Your motor bench, ready to control.</h1>
        <p>
          {workflow?.profile_name || 'No reviewed profile selected'}
          <span class="dot-separator">·</span>
          {connected ? 'Controller connected' : 'Controller disconnected'}
        </p>
      </div>
      <button class="text-button" onclick={() => void navigate('configure')}
        >Edit configuration</button
      >
      {#if !workflow?.run_available}<div class="message error">
          <div>
            <b>Control is unavailable</b>{#each workflow?.issues || [] as issue}<p>
                {issue}
              </p>{/each}<button class="secondary" onclick={() => void navigate('configure')}
              >Review configuration</button
            >
          </div>
        </div>{/if}
      <section class="motor-control" aria-label="Motor control">
        <div class="operating-status">
          <i class:online={enabled}></i>{operatingStatus(telemetry, connected)}
        </div>
        <div class="command-indicator">{commandPercent}<span>%</span></div>
        <p class="command-caption">Commanded level <span>· not measured motor speed</span></p>
        <div class="slider-wrap">
          <label for="motor-command">Command within the reviewed test range <b>{percent}%</b></label
          ><input
            id="motor-command"
            type="range"
            min="0"
            max="100"
            step="1"
            bind:value={percent}
            disabled={!enabled || !workflow?.run_available}
          />
          <div class="slider-ends">
            <span>Configured stop request</span><span>Restricted maximum</span>
          </div>
        </div>
        <div class="run-actions">
          {#if state === 'Arming'}<button
              class="primary"
              disabled={!workflow?.run_available}
              onclick={confirmArmed}>Confirm ESC arming <span aria-hidden="true">→</span></button
            >{:else if !enabled}<button
              class="primary"
              disabled={!workflow?.run_available || state === 'EmergencyStop' || state === 'Fault'}
              onclick={enable}>Enable control <span aria-hidden="true">→</span></button
            >{:else}<button
              class="primary"
              disabled={!workflow?.run_available}
              onclick={sendCommand}>Apply command <span aria-hidden="true">→</span></button
            >{/if}<button
            class="secondary"
            disabled={!connected}
            onclick={() => {
              percent = 0;
              void control('disable');
            }}>Disable control</button
          ><button class="stop-button large-stop" onclick={stop}>■ STOP</button>
        </div>
        <p class="stop-note">
          No speed sensor is connected. A stop command does not prove the motor is physically
          stopped.<br /><b>Disconnect the motor battery to independently remove power.</b>
        </p>
      </section>
      <details class="disclosure">
        <summary>Details</summary>
        <dl class="summary-list">
          <div>
            <dt>Commanded pulse</dt>
            <dd>{telemetry?.pulse_us ?? '—'} µs</dd>
          </div>
          <div>
            <dt>PWM frequency / period</dt>
            <dd>
              {telemetry?.config.frequency ?? '—'} Hz / {telemetry?.period_us.toFixed(1) ?? '—'} µs
            </dd>
          </div>
          <div>
            <dt>Calculated duty</dt>
            <dd>{telemetry?.duty_percent.toFixed(3) ?? '—'}%</dd>
          </div>
        </dl>
        <svg class="wave" viewBox="0 0 1000 88" role="img" aria-label="Commanded PWM waveform"
          ><polyline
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
        <p>Commanded values only. No physical signal measurement is available.</p>
      </details>
    {/if}
    <details class="disclosure diagnostics">
      <summary>Diagnostics</summary>
      <p>
        Technical information for troubleshooting. These reports do not measure physical motor
        behavior.
      </p>
      <dl class="summary-list">
        <div>
          <dt>Internal controller state</dt>
          <dd>{state}</dd>
        </div>
        <div>
          <dt>Firmware version</dt>
          <dd>{view?.device.device?.firmware_version ?? 'Not connected'}</dd>
        </div>
        <div>
          <dt>Protocol / source</dt>
          <dd>
            {view?.device.device?.protocol_version ?? '—'} / {view?.device.device?.git_commit ??
              '—'}
          </dd>
        </div>
      </dl>
      <div class="button-row">
        <button class="secondary" onclick={() => void exportLogs()}>Export JSON</button><button
          class="secondary"
          onclick={() => void exportLogs(true)}>Export CSV</button
        ><button
          class="secondary"
          onclick={() =>
            void call<string>('export_logs', { csv: false })
              .then((t) => navigator.clipboard.writeText(t))
              .catch((e) => {
                error = friendlyError(e);
              })}>Copy logs</button
        ><button
          class="secondary"
          onclick={() => void call('heartbeat', { enabled: !view?.device.heartbeat })}
          >{view?.device.heartbeat ? 'Pause' : 'Enable'} heartbeat</button
        >
      </div>
      <label>Search logs<input bind:value={filter} /></label><label class="check"
        ><input type="checkbox" bind:checked={errorsOnly} />Errors only</label
      >
      <pre class="log-output">{entries
          .slice(-60)
          .map(
            (l) => `${new Date(l.timestamp_ms).toLocaleTimeString()} ${l.category}: ${l.message}`,
          )
          .join('\n') || 'No messages yet.'}{technicalError
          ? `\nLast error: ${technicalError}`
          : ''}</pre>
      <details>
        <summary>Build & installation output</summary>
        <pre>{view?.job.logs.join('\n') || 'No build has been started.'}</pre>
      </details>
      <form
        class="console"
        onsubmit={(e) => {
          e.preventDefault();
          ask(
            'Send diagnostic command',
            `Review this explicit diagnostic command: ${commandLine}. Existing safety checks still apply.`,
            async () => {
              await call('console', { line: commandLine, authorized: true });
              commandLine = '';
            },
          );
        }}
      >
        <label
          >Technical serial command<input bind:value={commandLine} placeholder="STATUS" /></label
        ><button class="secondary" type="submit">Review & send</button>
      </form>
    </details>
    <footer>
      <span>For secured, unloaded electric motor bench testing.</span><span
        >Software STOP is not an independent power disconnect.</span
      >
    </footer>
  </main>
  {#if modal}<dialog use:dialog class="confirmation" aria-labelledby="approval-title">
      <div class="eyebrow">OPERATOR CONFIRMATION</div>
      <h2 id="approval-title">{modal.title}</h2>
      <p class="modal-body">{modal.body}</p>
      <label class="check"
        ><input type="checkbox" bind:checked={consent} />I reviewed this action and secured the
        motor without a propeller or driven load.</label
      >{#if modal.physical}<label class="check"
          ><input type="checkbox" bind:checked={powerDisconnected} />The motor battery is physically
          disconnected and the red BEC wire is insulated.</label
        >{/if}
      <div class="button-row">
        <button class="stop-button" onclick={stop}>■ STOP</button><button
          class="secondary"
          onclick={() => (modal = null)}>Cancel</button
        ><button
          class="primary"
          disabled={!consent || (modal.physical && !powerDisconnected)}
          onclick={accept}>Confirm & continue</button
        >
      </div>
    </dialog>{/if}
</div>
