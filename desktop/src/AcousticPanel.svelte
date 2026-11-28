<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import type { Config } from './models';
  import {
    audioDefaults,
    audioGuidance,
    waveformPoints,
    commonTimeline,
    type AudioView,
    type AudioSettings,
    type Battery,
  } from './acoustics';
  export let simulated = false;
  export let battery: Battery | null = null;
  export let escModel = 'WANGCL 40A';
  export let behaviour = 'nothing';
  export let notes = '';
  export let onDraft: (draft: Config) => void;
  let panel: HTMLElement;
  let audio: AudioView | null = null,
    error = '',
    notice = '',
    opened = false,
    smartOpen = false,
    pending = false,
    polling = false;
  let device = '',
    microphones: { id: string; name: string }[] = [],
    settings: AudioSettings = { ...audioDefaults },
    fixture = 'three-long',
    label = 'ESC startup',
    observations = '';
  let left = '',
    right = '',
    showCompare = false,
    markNotes = '',
    resultNotes = '',
    source = '',
    outcome = 'inconclusive',
    sessionId = '',
    scenario = 'missing_phase';
  let patternName = '',
    patternMeaning = '',
    patternSource = '',
    patternStatus = 'user_labelled';
  $: recording = audio?.current;
  $: analysis = recording?.analysis;
  $: session = audio?.active_session;
  $: proposal = session?.report.proposals[0];
  $: selected = audio?.saved.filter((r) => [left, right].includes(r.id)) || [];
  async function refresh() {
    if (polling) return;
    polling = true;
    try {
      audio = await invoke<AudioView>('audio_snapshot');
    } catch (e) {
      error = String(e);
    } finally {
      polling = false;
    }
  }
  async function action(type: string, args: Record<string, unknown> = {}) {
    pending = true;
    error = '';
    try {
      await invoke('audio_action', { action: { type, ...args }, battery, escModel });
      if (type === 'smart_result') {
        resultNotes = '';
        source = '';
        outcome = 'inconclusive';
      }
      await refresh();
    } catch (e) {
      error = String(e);
    } finally {
      pending = false;
    }
  }
  onMount(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), 400);
    const hidden = () => {
      if (document.hidden)
        void invoke('audio_action', { action: { type: 'stop' }, battery, escModel }).catch(
          () => {},
        );
    };
    document.addEventListener('visibilitychange', hidden);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', hidden);
      void invoke('audio_action', { action: { type: 'stop' }, battery, escModel }).catch(() => {});
    };
  });
  async function devices() {
    try {
      microphones = await invoke('audio_devices');
    } catch (e) {
      error = String(e);
    }
  }
  export async function openSmart() {
    if (pending) return;
    smartOpen = true;
    panel?.scrollIntoView({ block: 'start', behavior: 'smooth' });
    await action('smart_start', { behaviour, notes });
  }
  export function openListening() {
    opened = true;
    panel?.scrollIntoView({ block: 'start', behavior: 'smooth' });
  }
  async function exportBundle() {
    try {
      const path = await invoke<string | null>('audio_export', { ids: selected.map((r) => r.id) });
      if (path) notice = `Local WAV + JSON bundle saved to ${path}`;
    } catch (e) {
      error = String(e);
    }
  }
</script>

<section class="acoustic-panel" bind:this={panel}>
  <div class="acoustic-heading">
    <div>
      <h2>Listen to your ESC</h2>
      <p>Local acoustic observations. Listening never commands the motor.</p>
    </div>
    <div class="button-row">
      <button class="secondary" disabled={!session} onclick={() => (smartOpen = !smartOpen)}
        >{smartOpen ? 'Hide assistant' : 'Show assistant'}</button
      ><button class="secondary" onclick={() => (opened = !opened)}
        >{opened ? 'Hide listening tools' : 'Open listening tools'}</button
      >
    </div>
  </div>
  {#if error || audio?.error}<p class="range-warning" role="alert">{error || audio?.error}</p>{/if}
  {#if notice}<p class="hint" role="status">{notice}</p>{/if}
  {#if smartOpen && session}
    <div class="smart-configure">
      <div class="panel-heading">
        <h3>Smart Configure</h3>
        <span class="badge">{session.report.verification}</span>
      </div>
      <p>{session.report.summary}</p>
      <p class="hint">
        Controller {session.context.device_id || 'identity unavailable'} · firmware {session.context
          .firmware || 'unavailable'} · profile {session.context.profile || 'unsaved'} · acknowledged
        signal {session.context.signal ? 'ON' : 'OFF'}. No unconnected sensors are assumed.
      </p>
      {#if session.report.missing.length}<details>
          <summary>Missing evidence ({session.report.missing.length})</summary>
          <ul>
            {#each session.report.missing as item}<li>{item}</li>{/each}
          </ul>
        </details>{/if}
      {#if proposal}<div class="next-investigation">
          <div class="eyebrow">NEXT USEFUL INVESTIGATION · OBSERVATIONAL ONLY</div>
          <h3>{proposal.title}</h3>
          <p>{proposal.why}</p>
          <p class="hint">What we expect to learn: {proposal.expected_learning}</p>
          <p class="hint">
            Variables: {proposal.variables.join(', ') || 'No controller parameter changes'}.
          </p>
          <ul>
            {#each proposal.safety as rule}<li>{rule}</li>{/each}
          </ul>
          <div class="parameter-grid">
            <label
              >Investigation result<select bind:value={outcome}
                ><option value="inconclusive">Inconclusive — still open</option><option
                  value="supports">Supports this explanation</option
                ><option value="contradicts">Evidence against this explanation</option></select
              ></label
            ><label
              >Evidence reference<input
                bind:value={source}
                placeholder="Manual page or dated bench record"
              /></label
            >
          </div>
          <label>What did you find?<textarea rows="2" bind:value={resultNotes}></textarea></label
          ><button
            class="secondary"
            disabled={pending}
            onclick={() =>
              void action('smart_result', {
                investigation: proposal.id,
                outcome,
                notes: resultNotes,
                source,
              })}>Record investigation result</button
          >
        </div>{:else}<p class="context-guidance">
          No uncompleted investigations remain in this scope. Review supported explanations and
          resolve recorded issues before any deliberate physical retest. No motor operation has been
          approved.
        </p>{/if}
      {#if session.report.recommendation}<div class="draft-recommendation">
          <h3>Suggested draft · hypothesis, not physical validation</h3>
          <p>{session.report.recommendation.reason}</p>
          <p class="hint">
            {session.report.recommendation.evidence.join(' · ')} · {session.report.recommendation
              .simulation_valid
              ? 'Passed simulated firmware safety checks'
              : 'Not supported by simulated policy'}
          </p>
          <button
            class="secondary"
            onclick={() =>
              session?.report.recommendation && onDraft(session.report.recommendation.draft)}
            >Copy recommendation into editable draft</button
          >
        </div>{/if}
      <details>
        <summary>Possible explanations & evidence</summary
        >{#each session.report.hypotheses as h}<article class="hypothesis">
            <h3>{h.description}</h3>
            <b>{h.confidence}</b>
            <p class="hint">Supporting: {h.supporting.join('; ') || 'None recorded'}</p>
            <p class="hint">Against: {h.contradictory.join('; ') || 'None recorded'}</p>
            <p class="hint">Outstanding: {h.questions.join('; ') || 'Investigation recorded'}</p>
            <p class="hint">
              References: {h.documentation.join('; ') || 'No applicable documentation recorded'}
            </p>
            {#if h.next}<p class="hint">Next: {h.next}</p>{/if}
          </article>{/each}
      </details>
      <details>
        <summary>Diagnostic memory ({session.results.length} results)</summary
        >{#each session.results as result}<p class="hint">
            {new Date(result.timestamp_ms).toLocaleString()} · {result.investigation}: {result.outcome}
            · {result.notes} [{result.source}] {result.simulated ? 'SIMULATION' : ''}
          </p>{/each}
        <p class="hint">
          {session.report.acoustic_comparisons.length} acoustic comparisons recorded. Completed checks
          are reused only for matching controller, firmware, battery and configuration scope.
        </p>
      </details>
    </div>
  {/if}
  <details class="session-library">
    <summary>Previous diagnostic sessions</summary>
    <div class="button-row">
      <select bind:value={sessionId} aria-label="Previous diagnostic session"
        ><option value="">Select session</option>{#each audio?.sessions || [] as s}<option
            value={s.id}
            >{new Date(s.modified_ms).toLocaleString()} · {s.context.profile || s.context.esc_model}
            {s.context.simulated ? '· simulation' : ''}</option
          >{/each}</select
      ><button
        class="secondary"
        disabled={!sessionId || pending}
        onclick={() => {
          smartOpen = true;
          void action('smart_resume', { id: sessionId });
        }}>Resume selected session</button
      >
    </div>
  </details>
  {#if opened}
    <div class="audio-controls">
      <label
        >Microphone<select bind:value={device} onfocus={devices}
          ><option value="">System microphone</option>{#each microphones as mic}<option
              value={mic.id}>{mic.name}</option
            >{/each}</select
        ></label
      ><button
        class="primary"
        disabled={pending || audio?.listening || audio?.starting}
        onclick={() => void action('start', { device, settings })}>Start listening</button
      ><button
        class="secondary"
        disabled={!audio?.listening && !audio?.starting}
        onclick={() => void action('stop')}>Stop listening</button
      >
    </div>
    <p class="hint">
      {audio?.starting
        ? 'Waiting for microphone permission / opening input…'
        : audio?.listening
          ? 'Microphone active · maximum recording 60 seconds'
          : 'Microphone off'} · Mono · {analysis?.sample_rate || '—'} Hz · No audio leaves this Mac. Permission
      is requested only when you start listening.
    </p>
    <div class="audio-metrics">
      <label
        >Microphone volume<meter
          min="0"
          max="0.3"
          value={analysis?.rms || 0}
          aria-label="Live microphone volume"
        ></meter></label
      ><span><b>{analysis?.beeps.length || 0}</b> detected beeps</span><span
        ><b>{((analysis?.duration_ms || 0) / 1000).toFixed(1)} s</b> duration</span
      ><span
        >{analysis?.dominant_hz ? `${analysis.dominant_hz.toFixed(0)} Hz` : 'No current tone'}</span
      >
    </div>
    <p class="hint">Waveform: latest input window (flat after capture ends).</p>
    <svg class="audio-waveform" viewBox="0 0 800 80" role="img" aria-label="Live audio waveform"
      ><line x1="0" y1="40" x2="800" y2="40" stroke="currentColor" opacity="0.2" /><polyline
        points={waveformPoints(analysis?.waveform || [])}
        fill="none"
        stroke="currentColor"
        stroke-width="1.5"
      /></svg
    >
    {#if recording}<p class="context-guidance">
        {recording.simulated ? 'SIMULATED AUDIO · ' : ''}{analysis?.summary}
      </p>
      <p>{audioGuidance(analysis || null)}</p>
      <p class="hint">
        Measurements: acoustic amplitude, tone frequencies and durations. Interpretation:
        unconfirmed ESC meaning. Microphone sound does not measure motor RPM, battery voltage or
        current, or prove arming.
      </p>
      <div class="beep-timeline" aria-label="Detected beep timeline">
        {#each analysis?.beeps || [] as beep}<span
            class:long={beep.long}
            style:left={`${(beep.start_ms / Math.max(1, analysis?.duration_ms || 1)) * 100}%`}
            style:width={`${Math.max(0.5, (beep.duration_ms / Math.max(1, analysis?.duration_ms || 1)) * 100)}%`}
            title={`${beep.long ? 'Long' : 'Short'} · ${beep.frequency_hz.toFixed(0)} Hz · ${beep.duration_ms.toFixed(0)} ms`}
          ></span>{/each}
      </div>
      <details>
        <summary>Sound & device event timeline</summary>
        <p class="hint">
          Offsets use the host monotonic clock and sample positions. Device events are host-observed
          times, not exact ESC acoustic latency. Synthetic fixture events are illustrative.
        </p>
        <table>
          <thead><tr><th>Offset</th><th>Event / measurement</th></tr></thead><tbody
            >{#each commonTimeline(recording).slice(-100) as event}<tr
                ><td>{event.offset_ms.toFixed(0)} ms</td><td>{event.kind} · {event.description}</td
                ></tr
              >{/each}</tbody
          >
        </table>
        <div class="button-row">
          <input
            aria-label="Timestamped operator event notes"
            bind:value={markNotes}
            placeholder="Operator observation / power connection"
          /><button
            class="secondary"
            onclick={() => void action('mark', { kind: 'esc_power_connected', notes: markNotes })}
            >Mark ESC power connection</button
          ><button
            class="secondary"
            onclick={() => void action('mark', { kind: 'operator_observation', notes: markNotes })}
            >Record timed observation</button
          >
        </div>
      </details>
      {#each audio?.interpretations || [] as interpretation}<p class="hint">
          {interpretation}
        </p>{/each}
    {/if}
    <div class="parameter-grid">
      <label>Recording label<input bind:value={label} /></label><label
        >Recording observations<input bind:value={observations} /></label
      >
    </div>
    <div class="button-row">
      <button
        class="primary"
        disabled={pending || !recording || audio?.listening || audio?.starting}
        onclick={() => void action('save', { label, observations })}>Save recording</button
      ><button
        class="secondary"
        disabled={audio?.listening || audio?.starting || pending}
        onclick={() => void action('clear')}>Clear diagnostic results</button
      ><button class="secondary" onclick={() => (showCompare = !showCompare)}
        >Compare recordings</button
      >
    </div>
    {#if showCompare}<div class="recording-comparison">
        <div class="parameter-grid">
          {#each ['left', 'right'] as side}<label
              >{side === 'left' ? 'First recording' : 'Second recording'}<select
                value={side === 'left' ? left : right}
                onchange={(e) => {
                  if (side === 'left') left = e.currentTarget.value;
                  else right = e.currentTarget.value;
                }}
                ><option value="">Choose recording</option>{#each audio?.saved || [] as r}<option
                    value={r.id}
                    >{r.label} · {new Date(r.timestamp_ms).toLocaleString()}
                    {r.simulated ? '· simulation' : ''}</option
                  >{/each}</select
              ></label
            >{/each}
        </div>
        <div class="button-row">
          <button
            class="secondary"
            disabled={!left || !right || pending}
            onclick={() => void action('compare', { left, right })}
            >Compare selected recordings</button
          ><button class="secondary" disabled={!selected.length} onclick={exportBundle}
            >Export WAV + JSON bundle</button
          >
        </div>
        <div class="parameter-grid">
          {#each selected as r}<article>
              <h3>{r.label}</h3>
              <p>{r.analysis.summary}</p>
              <p class="hint">
                {r.analysis.beeps.length} beeps · {r.analysis.duration_ms.toFixed(0)} ms · repetition
                {r.analysis.repeating_unit || 'none'} · {r.analysis.trend}
              </p>
              <p class="hint">
                {r.analysis.beeps
                  .map(
                    (b) =>
                      `${b.frequency_hz.toFixed(0)} Hz / ${b.duration_ms.toFixed(0)} ms / gap ${b.silence_before_ms.toFixed(0)} ms`,
                  )
                  .join('; ')}
              </p>
              <button class="text-button" onclick={() => void action('label', { id: r.id, label })}
                >Rename using recording label</button
              ><button class="text-button" onclick={() => void action('delete', { id: r.id })}
                >Delete recording</button
              >
            </article>{/each}
        </div>
        {#if audio?.comparison}<p class="context-guidance">
            {audio.comparison.similar
              ? 'Similar measured sequences; meaning remains unknown.'
              : 'Sequences differ.'} Δ count {audio.comparison.count_difference}; Δ mean frequency {audio.comparison.mean_frequency_difference_hz.toFixed(
              0,
            )} Hz; Δ mean duration {audio.comparison.mean_duration_difference_ms.toFixed(0)} ms; Δ mean
            interval {audio.comparison.mean_interval_difference_ms.toFixed(0)} ms; repetition {audio
              .comparison.repetition_changed
              ? 'changed'
              : 'unchanged'}.
          </p>{/if}
      </div>{/if}
    <details>
      <summary>Advanced acoustic settings & local pattern library</summary>
      <p class="hint">
        Thresholds apply to the next recording. A dominant tone can come from another sound source;
        the microphone does not identify an ESC.
      </p>
      <div class="parameter-grid">
        {#each [{ key: 'minimum_rms', label: 'Minimum RMS amplitude' }, { key: 'noise_multiplier', label: 'Noise multiplier' }, { key: 'tonal_fraction', label: 'Tonal energy fraction' }, { key: 'minimum_beep_ms', label: 'Minimum beep · ms' }, { key: 'gap_ms', label: 'Silence separation · ms' }, { key: 'long_beep_ms', label: 'Long beep threshold · ms' }, { key: 'minimum_hz', label: 'Lowest tone · Hz' }, { key: 'maximum_hz', label: 'Highest tone · Hz' }] as field}<label
            >{field.label}<input
              type="number"
              step="any"
              value={settings[field.key as keyof AudioSettings]}
              oninput={(e) =>
                (settings = { ...settings, [field.key]: Number(e.currentTarget.value) })}
            /></label
          >{/each}
      </div>
      <label>Local pattern name<input bind:value={patternName} /></label><label
        >Possible meaning<input bind:value={patternMeaning} /></label
      ><label>Source reference<input bind:value={patternSource} /></label><label
        >Pattern evidence<select bind:value={patternStatus}
          ><option value="user_labelled">User labelled — unconfirmed</option><option
            value="experimental">Experimental hypothesis</option
          ><option value="documented">Applicable documentation</option><option value="verified"
            >Reliable physical verification</option
          ></select
        ></label
      >
      <p class="hint">
        Choose the first recording above. Synthetic data cannot establish a confirmed physical
        meaning. No WANGCL beep meanings are pre-certified.
      </p>
      <button
        class="secondary"
        disabled={!left}
        onclick={() =>
          void action('pattern', {
            recording: left,
            name: patternName,
            manufacturer: escModel.split(' ')[0],
            model: escModel,
            meaning: patternMeaning,
            source: patternSource,
            verification: patternStatus,
          })}>Save local beep pattern</button
      >{#each audio?.patterns || [] as p}<p class="hint">
          {p.name} · {p.verification} · {p.source || 'no reference'}
        </p>{/each}
    </details>
  {/if}
  {#if simulated}<details class="audio-simulation">
      <summary>Simulation · synthetic audio & automatic diagnosis</summary>
      <div class="button-row">
        <select bind:value={fixture} aria-label="Synthetic audio fixture"
          >{#each ['single', 'three', 'three-long', 'warning', 'ascending', 'descending', 'noise', 'silence', 'overlap', 'vibration'] as value}<option
              {value}>{value}</option
            >{/each}</select
        ><button
          class="secondary"
          disabled={pending || audio?.listening || audio?.starting}
          onclick={() => {
            opened = true;
            void action('synthetic', { fixture, settings });
          }}>Generate synthetic audio</button
        >
      </div>
      <div class="button-row">
        <select bind:value={scenario} aria-label="Smart Configure simulation scenario"
          >{#each [{ id: 'incorrect_arming', label: 'Incorrect arming configuration' }, { id: 'missing_signal', label: 'Missing control signal' }, { id: 'repeating_warning', label: 'Repeating warning tones' }, { id: 'incompatible_configuration', label: 'Incompatible configuration' }, { id: 'missing_phase', label: 'Missing motor phase' }, { id: 'successful_startup', label: 'Successful simulated startup' }, { id: 'communication_failure', label: 'Communication failure' }] as value}<option
              value={value.id}>{value.label}</option
            >{/each}</select
        ><button
          class="secondary"
          disabled={pending}
          onclick={() => {
            smartOpen = true;
            void action('smart_simulation', { scenario });
          }}>Run automatic simulated diagnosis</button
        >
      </div>
      <p class="hint">
        Synthetic ground truth, not discovery from sounds. This loop never touches a real device or
        validates physical hardware.
      </p>
    </details>{/if}
</section>
