<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import type { View } from './models';
  export let device: View['device'] | undefined;
  export let onRefresh: () => Promise<void>;
  let confirming = false,
    isolated = false,
    pending = false,
    error = '';
  $: supported = !!device?.device?.features.includes('isolated-pwm-capture-gpio32-v1');
  $: progress = device?.pwm_test;
  $: blocked =
    !device?.connected ||
    device?.telemetry?.state !== 'Disarmed' ||
    !!device?.telemetry?.signal ||
    !!progress?.active ||
    !!device?.pwm_test_pending ||
    (!!progress && (device?.pwm_cases?.length || 0) < progress.completed);
  $: cases = device?.pwm_cases || [];
  $: latest = cases.at(-1);
  function modal(node: HTMLDialogElement) {
    node.showModal();
    return {
      destroy() {
        node.close();
      },
    };
  }
  async function run() {
    pending = true;
    error = '';
    try {
      await invoke('pwm_self_test', { authorized: true, isolatedAndWired: isolated });
      confirming = false;
      await onRefresh();
    } catch (e) {
      error = String(e);
    } finally {
      pending = false;
    }
  }
  async function stop() {
    await invoke('emergency_stop');
    confirming = false;
    await onRefresh();
  }
</script>

<section class="acoustic-panel pwm-self-test">
  <div class="panel-heading">
    <div>
      <h2>Test the electrical PWM signal</h2>
      <p>GPIO32 measures GPIO25 edges independently of LEDC configuration readback.</p>
    </div>
    <button
      class="primary"
      disabled={blocked || !supported || pending}
      onclick={() => {
        isolated = false;
        confirming = true;
      }}>Test PWM Signal</button
    >
  </div>
  {#if !supported}<p class="hint">
      {device?.simulated
        ? 'Physical capture requires an ESP32; practice mode cannot provide measured results.'
        : device?.device?.pwm_capture_error ||
          'Install GPIO32 capture firmware through Setup first. No physical measurement is available yet.'}
    </p>{:else if blocked && !progress?.active}<p class="hint">
      Recover explicitly to disarmed with signal OFF before testing. The self-test never clears STOP
      or a fault.
    </p>{/if}
  <details>
    <summary>Loopback wiring · ESC disconnected</summary>
    <svg
      viewBox="0 0 650 160"
      role="img"
      aria-label="USB powers ESP32. Jumper GPIO25 output to GPIO32 input. ESC signal and battery physically disconnected."
    >
      <rect x="12" y="15" width="260" height="125" rx="12" fill="none" stroke="currentColor" /><text
        x="28"
        y="40"
        fill="currentColor">ESP32 · USB powered</text
      ><text x="28" y="78" fill="currentColor">GPIO25 OUT</text><text
        x="28"
        y="115"
        fill="currentColor">GPIO32 IN</text
      ><path d="M 272 73 H 330 V 110 H 272" fill="none" stroke="#8fe4c0" stroke-width="4" /><text
        x="350"
        y="58"
        fill="currentColor">ESC SIGNAL: DISCONNECTED</text
      ><text x="350" y="91" fill="currentColor">ESC BATTERY: DISCONNECTED</text><text
        x="350"
        y="124"
        fill="currentColor">BEC +5 V insulated</text
      >
    </svg>
    <p class="hint">
      Verify GPIO32 is exposed on your actual board header. Firmware uses it as an input with
      internal pulls disabled. Keep the jumper on this USB-powered ESP32 only; an optional 10 kΩ
      GPIO32-to-GND resistor helps avoid floating input when unwired. No ESC or 5 V connection
      belongs in this loop.
    </p>
  </details>
  {#if progress}<div aria-live="polite">
      <b>{progress.active ? 'Isolated test running' : progress.verdict.toUpperCase()}</b> · {progress.completed}/{progress.total}
      points · diagnostic output requested {progress.output_enabled
        ? 'ON (ESC must remain disconnected)'
        : 'OFF'}
      <p>{progress.message}</p>
      <p class="hint">
        Capture: GPIO{progress.input_pin}, {progress.capture_hz.toLocaleString()} ticks/s. Physical edge
        timing shares the MCU clock; this does not measure voltage or verify ESC operation.
      </p>
    </div>
    {#if progress.active}<button class="stop-button" onclick={stop}>Stop self-test</button
      >{/if}{/if}
  {#if latest?.measured}<p class="hint">
      Latest GPIO32 capture: {latest.measured.high_us.toFixed(3)} µs high / {latest.measured.low_us.toFixed(
        3,
      )} µs low · {latest.measured.frequency_hz.toFixed(3)} Hz · {latest.measured.duty_percent.toFixed(
        4,
      )}% · {latest.measured.high_jitter_us.toFixed(3)} µs high jitter p-p. {cases.length}/{progress?.completed ||
        0} measurement records received.
    </p>{/if}
  {#if cases.length}<details>
      <summary>Measured results · {cases.length} captured test points</summary>
      <div class="table-scroll">
        <table>
          <thead
            ><tr
              ><th>Requested</th><th>High / low</th><th>Period / frequency</th><th>Duty / jitter</th
              ><th>Result</th></tr
            ></thead
          ><tbody
            >{#each cases as result}<tr
                ><td>{result.requested.frequency_hz} Hz · {result.requested.pulse_us} µs</td><td
                  >{#if result.measured}{result.measured.high_us.toFixed(3)} / {result.measured.low_us.toFixed(
                      3,
                    )} µs{:else}No complete captured pulses{/if}</td
                ><td
                  >{#if result.measured}{result.measured.period_us.toFixed(3)} µs / {result.measured.frequency_hz.toFixed(
                      3,
                    )} Hz{:else}Not established{/if}</td
                ><td
                  >{#if result.measured}{result.measured.duty_percent.toFixed(4)}% / {result.measured.high_jitter_us.toFixed(
                      3,
                    )} µs p-p{:else}Not established{/if}</td
                ><td>{result.status.toUpperCase()}</td></tr
              ><tr
                ><td colspan="5"
                  ><p class="hint">{result.reason} Next: {result.next_action}</p>
                  {#if result.measured}<p class="hint">
                      High range {result.measured.min_high_us.toFixed(
                        3,
                      )}–{result.measured.max_high_us.toFixed(3)} µs · period jitter {result.measured.period_jitter_us.toFixed(
                        3,
                      )} µs · missing {result.measured.missing_pulses} · interruptions {result
                        .measured.interruptions} · invalid edges {result.measured.invalid_edges} · dropped
                      {result.measured.dropped_edges} · edges while disabled {result.disabled_edges} ·
                      16-bit duty error {result.measured.duty_count_error.toFixed(3)} counts
                    </p>{/if}</td
                ></tr
              >{/each}</tbody
          >
        </table>
      </div>
    </details>{/if}
  {#if error}<p class="range-warning" role="alert">{error}</p>{/if}
</section>
{#if confirming}<dialog use:modal class="confirmation" aria-labelledby="pwm-isolation-title">
    <h2 id="pwm-isolation-title">Isolate the ESC before testing</h2>
    <p>
      This runs a fixed sweep at 40, 50, 100 and 400 Hz with 999–2000 µs pulses. It is an electrical
      generator test, never a motor test. It takes about 12 seconds, restores the prior timer and
      leaves output OFF.
    </p>
    <label class="check"
      ><input type="checkbox" bind:checked={isolated} />I physically disconnected BOTH the ESC
      signal wire and ESC battery, insulated the BEC wire, verified GPIO32 on this board and
      connected GPIO25 directly to GPIO32.</label
    >
    <p>
      Do not reconnect the ESC until the test ends and output is OFF. STOP cancels the sweep and
      preserves its latch.
    </p>
    <div class="button-row">
      <button class="secondary" onclick={() => (confirming = false)}>Cancel</button><button
        class="primary"
        disabled={!isolated || pending}
        onclick={run}>Start isolated self-test</button
      >
    </div>
  </dialog>{/if}
