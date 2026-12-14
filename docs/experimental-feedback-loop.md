# Experimental feedback loop

The application now connects proposal → explicit approval → capture health check → bounded bench observation → STOP → software analysis → result comparison → next proposal. It does not search an undocumented ESC's throttle range or claim a working motor from audio.

## Operator flow

1. Connect compatible firmware in Setup and open Configure. If emergency STOP or a fault is latched, a prominent banner explains that physical tests are blocked. **Recover to disarmed · signal OFF** requires explicit approval with battery power disconnected. Recovery cancels the worker, waits for STOP processing and requests the existing DISARM / SIGNAL OFF commands. Nothing resumes automatically.
2. **Start investigation** reviews acknowledged settings, prior scoped observations and captured audio. Eligible saved recordings are automatically reanalysed. No microphone or motor command starts from this action.
3. The next proposal states its variable, rationale, evidence to collect, current pulse/frequency, observation duration and battery condition. Unknown WANGCL settings are not invented. The currently validated physical capability remains a fixed 50 Hz / 1000 µs diagnostic hypothesis within the firmware's conservative range. Other frequencies/pulses are not proposed without an applicable capability/specification.
4. **Approve supported physical test** separately authorizes the single proposal and microphone capture. The app first checks that real samples arrive. A missing/denied microphone prevents the signal test. The controller must remain compatible, disarmed and signal OFF. Powered startup additionally requires independent waveform evidence and consistent SDK readback. A stale/unsupported proposal is rejected.
5. The existing native executor requests configuration and ARM, without CONFIRM_ARMED or throttle. Capture/device events are collected during the eight-second observation. The executor ends with priority STOP. Operator STOP, navigation/hide, disconnect, capture failure, reported unexpected movement or an imported instrument alarm interrupt the sequence; no later physical step is scheduled.
6. The saved WAV is analysed automatically, segmentation candidates are compared, features/classification are persisted, previous results are compared and hypotheses are updated. The next physical test always needs another approval. After the bounded test's STOP, recovery is explicit again.

**STOP and signal OFF are different.** Existing firmware STOP restores the configured stop pulse and latches EmergencyStop; an already-enabled signal may remain enabled. DISARM also retains the signal setting. Explicit recovery sends SIGNAL OFF after DISARM, with no arming command. The software does not silently change those firmware semantics. Stop-pulse validity and the ESC's signal-loss response are still unknown. Physical battery disconnection is the independent means of removing motor power.

## Implementation

- `esc-diagnostics::feedback` is a pure Rust candidate planner and result interpreter. It has no transport or command sender. Candidates are keyed to controller/firmware, configuration, ESC/battery scope and investigation type. Previously completed/actually actuated candidates are not automatically repeated. A failure before signal output may be proposed again after its cause is corrected, with fresh approval. Candidate selection never changes settings in response to twitching.
- `lab-host::coordinator` owns the native worker, cancellation and phases: software review, waiting for approval, recording, analysing, comparing, physical verification required, stopped and fault/error. Actual state is re-read before actuation through the existing validated backend; firmware remains authoritative. No active worker/approval is restored on launch.
- Each append-only result contains the candidate/configuration, controller/firmware context, observed acknowledged peripheral state, recording ID and acoustic features/events, classification/confidence, available operator/instrument observations, outcome, comparisons and uncertainties. Incomplete/cancelled attempts remain incomplete; their failure reason is preserved. Session timelines link the result IDs. Exports include immutable result JSON alongside captures and instrument imports.
- Working profiles retain applicable experiment evidence for the controller, firmware and configuration. Existing independent signal/stop/arming/rotation qualification remains required. An acoustic candidate cannot qualify a profile. Compatible validated profiles still reopen Run with control disabled; fresh explicit enable and arming confirmation remain required.

The coordinator's simulation path uses the existing transport and a synthetic audio fixture to exercise orchestration. It does not implement a new ESC model or provide evidence about WANGCL behavior.

## Acoustic processing

The tonal segmenter now uses adaptive spectral noise estimation, separate onset/retention thresholds (hysteresis), minimum duration, short-gap merging, frequency continuity and harmonic grouping. Offline analysis tries seven bounded detection profiles. Selection scores SNR, concentration and event continuity, with a fragmentation penalty; it no longer rewards producing more segments. Persistent fingerprints and repeating sequences remain descriptions without invented beep meanings.

The separate `esc-audio::behaviour` classifier extracts STFT spectral entropy/positive flux, dominant-frequency variation, harmonic energy, periodic autocorrelation, RMS/envelope variation, activity continuity and episode duration. Window/threshold settings are validated and adjustable under advanced audio settings. Actual analysis-window geometry and extracted features are stored. Short recordings that cannot fill one window are inconclusive, not confidently labelled silence.

Candidate categories are silence, background noise, isolated tonal beep, repeating beep pattern, possible startup melody, irregular vibration, possible twitching, possible sustained rotation and unknown acoustic activity. Confidence is a deterministic heuristic score, not a calibrated probability. A continuous tone is not automatically called a beep or rotation. Sustained rotation candidates require persistent harmonic/periodic activity; they still may be another sound source. No acoustic classification establishes arming, RPM, mechanical clearance or safe operation.

The main view shows a concise category, confidence and visual activity timeline. FFT settings, individual events, input levels, manual recording controls and history are collapsed. Waveform decimation preserves local peaks rather than averaging high-frequency oscillations to zero; the display is scaled and raw RMS/peak remain separately labelled.

## Local examples and independent instruments

Under advanced audio, import a local WAV (up to 60 seconds, bounded size) and label recordings **Beeping**, **Twitching**, **Smooth rotation**, **Background noise** or **Unknown**. Features and labels stay local. Similar labelled examples are shown on subsequent analysis; two concordant close examples can refine an acoustic candidate at a capped confidence. Incorrect labels can mislead similarity, so they never become physical verification. Reference recordings are excluded from ESC session evidence and kept in a separate fingerprint category. They do not identify this ESC or its firmware. Analysis improvements need no ESP32 firmware changes.

The normalized instrument CSV and digital-edge imports described in [physical investigation](physical-investigation.md#instrument-imports) remain extensible for optical RPM, current, temperature, voltage and PWM measurements. Result interpretation reports whether an imported independent RPM observation agrees with or contradicts the acoustic rotation candidate. Instrument clock alignment/calibration must be established before validation; an old or unaligned RPM import is not synchronous ground truth. No live sensor driver or sensor connection is fabricated. Instrument-generated alarms request STOP; no undocumented current/temperature thresholds are invented.

## Audit findings and corrections

- The former proposal, physical executor, capture and offline analysis were separate operations. A successful test did not automatically produce a reusable experimental result or advance candidate planning. The coordinator now connects them while keeping physical execution outside the pure planner.
- Emergency STOP was buried in diagnostic text. It is now prominent, with explicit safe recovery and separate connected/peripheral/signal/acoustic/physical-operation status.
- A previously scheduled timeout could issue STOP after a later explicit recovery. Timeout generations now invalidate obsolete deadlines. Recovery also waits for worker cancellation and priority STOP consumption before queuing DISARM/SIGNAL OFF, preventing queued recovery commands from being discarded by STOP.
- Changing only the configuration's `selected` status invalidated otherwise unchanged evidence. Scope keys now normalize that bookkeeping flag while retaining actual parameter, controller, firmware and battery changes.
- Tone-count-based optimisation favored fragmented interpretations. Coherence scoring, hysteresis and continuity address that failure; a wider merge gap is penalized when it bridges real silences rather than blindly merging all events.
- Recording finalisation could briefly report capture stopped before its WAV/metadata and analysis job existed. A finalisation phase now prevents the coordinator from racing those writes. Concurrent fingerprint updates are serialized, and immutable diagnostic JSON is published atomically to avoid partial-file reads.
- Failure interpretation previously overwrote an execution error with generic uncertainties. It now preserves the actual failure reason.
- Multichannel WAV import now uses the same strongest-channel conversion as capture rather than blindly selecting a possibly silent first channel.

Peripheral SDK readback was already implemented before this change: the firmware reports low-speed LEDC frequency/duty after hardware apply, using the installed SDK APIs rather than cached HAL duty. The actual ESP32 image still needs operator-approved installation and bench verification if the connected board runs an older image. Software/readback is not an independent GPIO25 waveform measurement.

## Saved recording audit

A read-only analysis of the existing 48 kHz, 60-second capture with 2,880,000 samples and 162 previously recorded tonal segments selected **62 segments** under the revised coherence scoring. Candidate parameter sets produced 28–94 segments. The deterministic acoustic category was **irregular vibration**, score **50/100**, with substantial pitch/amplitude variation and no reliable rotation conclusion. This does not prove which events are ESC beeps, motor vibration or background sound. Reducing event count alone is not proof of improved physical interpretation; playback/operator examples and synchronized instruments remain necessary.

The source WAV/metadata were not modified; only a temporary aggregate audit report was written outside the repository. Reproduce software analysis on a permitted recording with:

```sh
cargo run -p esc-audio --example inspect --locked -- /path/to/capture.wav
```

## Remaining bench acceptance

Establish exact-unit documentation applicability, a GPIO25 waveform and voltage at the ESC input, reproducible power/signal sequencing and independently observed stop/arming behavior. Use aligned optical RPM and current/temperature measurements to validate acoustic candidates and motor/supply compatibility. Unknown beep meanings remain unknown. No unattended parameter search, automatic throttle escalation, automatic fault recovery or automatic Run approval is implemented.

No real port, microphone or playback device was opened during development; no firmware was flashed and no motor was actuated. Host/simulation checks and successful compilation do not establish a working physical WANGCL configuration.

## Automated validation

- 84 Rust host tests passed, covering the portable state machine/protocol, acoustic recovery and classification, candidate selection, automatic comparison, coordinated simulated execution, cancellation/recovery, persistence, reference isolation and existing safety restrictions.
- 12 frontend unit tests and 9 browser flows passed, including the approved capture/result cycle, STOP recovery, sensor-alarm STOP, retained Setup/Configure/Run navigation and returning profiles with control disabled.
- Formatting, strict host/desktop Clippy and Svelte/TypeScript/accessibility checks passed.
- `cargo xtask build` produced the native macOS bundle. `cargo xtask firmware-build` compiled the actual original ESP32 image against the installed ESP-IDF toolchain, without flashing.

Synthetic audio and simulated transport validate the implementation, not physical WANGCL arming or rotation. The saved physical recording was used read-only for DSP investigation.
