<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import type { AudioView } from './acoustics';
  import { acousticLabel } from './transmitter';
  export let simulated = false;
  let audio: AudioView | null = null,
    error = '',
    microphone = '',
    microphones: { id: string; name: string }[] = [];
  let polling = false,
    finishing = false,
    saved = '',
    wasListening = false;
  const action = (value: Record<string, unknown>) =>
    invoke('audio_action', {
      action: value,
      battery: null,
      escModel: 'WANGCL 40A — pulse meanings unverified',
    });
  async function refresh() {
    if (polling) return;
    polling = true;
    try {
      audio = await invoke<AudioView>('audio_snapshot');
      if (wasListening && !audio.listening && !audio.starting) finishing = true;
      wasListening = audio.listening;
      if (
        finishing &&
        audio.current &&
        !audio.listening &&
        !audio.starting &&
        !audio.analyzing &&
        !(audio as AudioView & { finalizing?: boolean }).finalizing &&
        saved !== audio.current.id
      ) {
        saved = audio.current.id;
        finishing = false;
        if (!audio.error) {
          await action({
            type: 'save',
            label: 'Throttle observation',
            observations:
              'Optional microphone observation. No automatic motor control or physical rotation verification.',
          });
          const snapshot = await invoke<AudioView>('audio_snapshot');
          const stored = snapshot.saved
            .filter(
              (r) =>
                r.timestamp_ms === audio?.current?.timestamp_ms &&
                r.label === 'Throttle observation',
            )
            .at(-1);
          await action({ type: 'reanalyze', id: stored?.id || '', automatic: true, settings: {} });
        }
      }
    } catch (e) {
      error = String(e);
    } finally {
      polling = false;
    }
  }
  async function start() {
    error = '';
    try {
      if (simulated) {
        await action({ type: 'synthetic', fixture: 'three', settings: {} });
        finishing = true;
      } else await action({ type: 'start', device: microphone, settings: {} });
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }
  async function stop() {
    try {
      await action({ type: 'stop' });
      finishing = true;
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }
  onMount(() => {
    void refresh();
    if (!simulated)
      void invoke<typeof microphones>('audio_devices')
        .then((v) => (microphones = v))
        .catch((e) => (error = String(e)));
    const timer = setInterval(() => void refresh(), 500);
    const hide = () => {
      if (document.hidden) void stop();
    };
    document.addEventListener('visibilitychange', hide);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', hide);
      void action({ type: 'pause_audio' }).catch(() => {});
    };
  });
</script>

<section class="audio-card" aria-label="Optional acoustic monitoring">
  <div class="section-top">
    <div>
      <span class="eyebrow">OPTIONAL · LOCAL AUDIO</span>
      <h3>Listen to the motor</h3>
    </div>
    <span class="tag">{audio?.listening ? '● Listening' : 'Microphone off'}</span>
  </div>
  <div class="audio-row">
    <div>
      <strong class="sound-label"
        >{audio?.starting
          ? 'Opening microphone…'
          : audio?.listening
            ? 'Listening…'
            : acousticLabel(audio?.current?.analysis.behaviour?.category)}</strong
      >
      <p>
        {audio?.analyzing
          ? 'Analysing the recording…'
          : 'Sound is an observation, never an arming or throttle instruction.'}
      </p>
    </div>
    <meter aria-label="Microphone level" min="0" max="0.1" value={audio?.current?.analysis.rms || 0}
    ></meter>
  </div>
  <div class="button-row">
    <button
      class="secondary"
      disabled={!!audio?.starting || !!audio?.listening || !!audio?.analyzing}
      onclick={start}>{simulated ? 'Load practice recording' : 'Start listening'}</button
    ><button class="quiet" disabled={!audio?.starting && !audio?.listening} onclick={stop}
      >Stop listening</button
    >
  </div>
  {#if !simulated}<details>
      <summary>Microphone</summary><label
        >Audio input<select
          bind:value={microphone}
          disabled={!!audio?.listening || !!audio?.starting}
          ><option value="">System microphone</option>{#each microphones as mic}<option
              value={mic.id}>{mic.name}</option
            >{/each}</select
        ></label
      >
    </details>{/if}
  {#if error || audio?.error}<p class="error" role="alert">{error || audio?.error}</p>{/if}
  {#if audio?.current}<p class="hint">
      {audio.current.simulated ? 'Practice recording · ' : ''}Saved locally with device events and
      throttle commands. No RPM measurement. Capture ends within 60 seconds.
    </p>{/if}
</section>
