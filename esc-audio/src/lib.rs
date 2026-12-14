//! Observational acoustic measurements. A tone is never proof of ESC arming or its source.
pub mod behaviour;
use rustfft::{num_complex::Complex, Fft, FftPlanner};
use serde::{Deserialize, Serialize};
use std::{io::Cursor, sync::Arc};
const SIZE: usize = 1024;
const HOP: usize = 512;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub minimum_rms: f32,
    pub noise_multiplier: f32,
    pub tonal_fraction: f32,
    pub minimum_beep_ms: f32,
    pub gap_ms: f32,
    pub long_beep_ms: f32,
    pub minimum_hz: f32,
    pub maximum_hz: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            minimum_rms: 0.004,
            noise_multiplier: 2.0,
            tonal_fraction: 0.35,
            minimum_beep_ms: 25.,
            gap_ms: 45.,
            long_beep_ms: 350.,
            minimum_hz: 80.,
            maximum_hz: 20000.,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        for (value, low, high, name) in [
            (self.minimum_rms, 0.0001, 0.5, "RMS threshold"),
            (self.noise_multiplier, 1.5, 20., "Noise multiplier"),
            (self.tonal_fraction, 0.25, 0.95, "Tonal fraction"),
            (self.minimum_beep_ms, 10., 500., "Minimum tone duration"),
            (self.gap_ms, 10., 200., "Silence gap"),
            (self.long_beep_ms, 100., 2000., "Long tone threshold"),
            (self.minimum_hz, 40., 2000., "Minimum frequency"),
            (self.maximum_hz, 2000., 20000., "Maximum frequency"),
        ] {
            if !value.is_finite() || value < low || value > high {
                return Err(format!("{name} must be {low}–{high}"));
            }
        }
        if self.minimum_beep_ms >= self.long_beep_ms {
            return Err("Long tone threshold must exceed minimum duration".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Beep {
    #[serde(default)]
    pub continuity: f32,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub snr_db: f32,
    pub start_ms: f32,
    pub duration_ms: f32,
    pub frequency_hz: f32,
    pub silence_before_ms: f32,
    pub long: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectralFrame {
    pub time_ms: f32,
    pub db: Vec<f32>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Analysis {
    pub behaviour: Option<Box<behaviour::Classification>>,
    pub sample_count: u64,
    pub peak: f32,
    pub recording_rms: f32,
    pub clipped_samples: u64,
    pub spectrogram: Vec<SpectralFrame>,
    pub sample_rate: u32,
    pub duration_ms: f32,
    pub rms: f32,
    pub noise_rms: f32,
    pub dominant_hz: Option<f32>,
    pub waveform: Vec<f32>,
    pub spectrum: Vec<f32>,
    pub beeps: Vec<Beep>,
    pub repeating_unit: Option<usize>,
    pub trend: String,
    pub summary: String,
}
struct Active {
    start: u64,
    end: u64,
    frequency: f32,
    frames: u32,
    confidence: f32,
    snr: f32,
}
pub struct Analyzer {
    rate: u32,
    settings: Settings,
    fft: Arc<dyn Fft<f32>>,
    pending: Vec<f32>,
    offset: u64,
    total: u64,
    active: Option<Active>,
    result: Analysis,
    energy: f64,
    spectral_stride: u64,
}
impl Analyzer {
    pub fn new(rate: u32, settings: Settings) -> Result<Self, String> {
        settings.validate()?;
        if !(8000..=192000).contains(&rate) {
            return Err("Microphone sample rate must be 8000–192000 Hz".into());
        }
        Ok(Self {
            rate,
            settings,
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            pending: vec![],
            offset: 0,
            total: 0,
            energy: 0.,
            spectral_stride: 8,
            active: None,
            result: Analysis {
                sample_rate: rate,
                noise_rms: 0.001,
                ..Default::default()
            },
        })
    }
    pub fn push(&mut self, samples: &[f32]) {
        self.total += samples.len() as u64;
        for sample in samples.iter().copied().filter(|s| s.is_finite()) {
            self.result.peak = self.result.peak.max(sample.abs());
            self.energy += (sample as f64).powi(2);
            self.result.clipped_samples += u64::from(sample.abs() >= 0.995);
        }
        self.result.sample_count = self.total;
        self.result.recording_rms = (self.energy / self.total.max(1) as f64).sqrt() as f32;
        self.pending.extend(
            samples
                .iter()
                .map(|v| if v.is_finite() { v.clamp(-1., 1.) } else { 0. }),
        );
        while self.pending.len() >= SIZE {
            self.frame();
            self.pending.drain(..HOP);
            self.offset += HOP as u64;
        }
        self.result.duration_ms = self.ms(self.total);
    }
    fn ms(&self, samples: u64) -> f32 {
        samples as f32 * 1000. / self.rate as f32
    }
    fn frame(&mut self) {
        let frame = &self.pending[..SIZE];
        let mean = frame.iter().sum::<f32>() / SIZE as f32;
        let rms = (frame.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / SIZE as f32).sqrt();
        let mut bins: Vec<_> = frame
            .iter()
            .enumerate()
            .map(|(i, x)| {
                Complex::new(
                    (x - mean)
                        * (0.5
                            - 0.5 * (std::f32::consts::TAU * i as f32 / (SIZE - 1) as f32).cos()),
                    0.,
                )
            })
            .collect();
        self.fft.process(&mut bins);
        let power: Vec<_> = bins[..SIZE / 2].iter().map(|b| b.norm_sqr()).collect();
        let total = power.iter().skip(1).sum::<f32>().max(1e-12);
        let low =
            ((self.settings.minimum_hz * SIZE as f32 / self.rate as f32).ceil() as usize).max(1);
        let high = ((self.settings.maximum_hz * SIZE as f32 / self.rate as f32) as usize)
            .min(SIZE / 2 - 2);
        let peak = (low..=high)
            .max_by(|a, b| power[*a].total_cmp(&power[*b]))
            .unwrap_or(1);
        let concentrated = power[peak - 1..=peak + 1].iter().sum::<f32>() / total;
        // Estimate broadband noise from the spectral median, not rejected tone RMS.
        let mut distribution = power[1..].to_vec();
        distribution.sort_by(f32::total_cmp);
        let noise_fraction = (distribution[distribution.len() / 2] / std::f32::consts::LN_2
            * (SIZE / 2) as f32
            / total)
            .clamp(0., 1.);
        let noise = rms * noise_fraction.sqrt();
        self.result.noise_rms = self.result.noise_rms * 0.8 + noise.max(1e-7) * 0.2;
        let second = (low..=high)
            .filter(|i| i.abs_diff(peak) > 3)
            .max_by(|a, b| power[*a].total_cmp(&power[*b]))
            .unwrap_or(peak);
        let ratio = second.max(peak) as f32 / second.min(peak).max(1) as f32;
        let unrelated = power[second] > power[peak] * 0.4 && (ratio - ratio.round()).abs() > 0.12;
        let denominator = power[peak - 1] - 2. * power[peak] + power[peak + 1];
        let adjustment = if denominator.abs() > 1e-12 {
            (0.5 * (power[peak - 1] - power[peak + 1]) / denominator).clamp(-0.5, 0.5)
        } else {
            0.
        };
        let frequency = (peak as f32 + adjustment) * self.rate as f32 / SIZE as f32;
        let holding = self.active.is_some();
        let tonal = rms
            >= self
                .settings
                .minimum_rms
                .max(self.result.noise_rms * self.settings.noise_multiplier)
                * if holding { 0.7 } else { 1. }
            && !unrelated
            && concentrated >= self.settings.tonal_fraction * if holding { 0.8 } else { 1. }
            && frequency >= self.settings.minimum_hz
            && frequency <= self.settings.maximum_hz;
        self.result.rms = rms;
        self.result.dominant_hz = tonal.then_some(frequency);
        self.result.waveform = frame
            .chunks(8)
            .map(|v| {
                v.iter()
                    .copied()
                    .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                    .unwrap_or(0.)
            })
            .collect();
        self.result.spectrum = power
            .chunks(8)
            .map(|v| (v.iter().sum::<f32>() / total).sqrt())
            .collect();
        if (self.offset / HOP as u64).is_multiple_of(self.spectral_stride) {
            if self.result.spectrogram.len() >= 256 {
                self.result.spectrogram =
                    self.result.spectrogram.iter().step_by(2).cloned().collect();
                self.spectral_stride *= 2;
            }
            self.result.spectrogram.push(SpectralFrame {
                time_ms: self.ms(self.offset),
                db: power
                    .chunks(8)
                    .map(|v| 10. * (v.iter().sum::<f32>() / total).max(1e-8).log10())
                    .collect(),
            });
        }
        if tonal {
            if self.active.as_ref().is_some_and(|a| {
                let prior = a.frequency / a.frames as f32;
                let ratio = prior.max(frequency) / prior.min(frequency).max(1.);
                let harmonic = (ratio - ratio.round()).abs() < 0.06 && ratio <= 4.;
                (prior - frequency).abs() > (frequency * 0.13).max(90.) && !harmonic
            }) {
                self.finish_beep();
            }
            let active = self.active.get_or_insert(Active {
                start: self.offset + SIZE as u64 / 2,
                end: self.offset + SIZE as u64 / 2,
                frequency: 0.,
                frames: 0,
                confidence: 0.,
                snr: 0.,
            });
            active.end = self.offset + (SIZE / 2 + HOP) as u64;
            active.frequency += frequency;
            active.frames += 1;
            active.confidence += concentrated;
            active.snr += 20. * (rms / self.result.noise_rms.max(1e-7)).max(1.).log10();
        } else if self
            .active
            .as_ref()
            .is_some_and(|a| self.ms(self.offset.saturating_sub(a.end)) >= self.settings.gap_ms)
        {
            self.finish_beep();
        }
    }
    fn finish_beep(&mut self) {
        if let Some(active) = self.active.take() {
            let duration = self.ms(active.end - active.start);
            if duration >= self.settings.minimum_beep_ms && self.result.beeps.len() < 1000 {
                let start = self.ms(active.start);
                let end = self
                    .result
                    .beeps
                    .last()
                    .map(|b| b.start_ms + b.duration_ms)
                    .unwrap_or(0.);
                self.result.beeps.push(Beep {
                    continuity: ((active.frames as f32 * HOP as f32)
                        / (active.end - active.start).max(1) as f32)
                        .min(1.),
                    confidence: active.confidence / active.frames as f32,
                    snr_db: active.snr / active.frames as f32,
                    start_ms: start,
                    duration_ms: duration,
                    frequency_hz: active.frequency / active.frames as f32,
                    silence_before_ms: (start - end).max(0.),
                    long: duration >= self.settings.long_beep_ms,
                });
            }
        }
    }
    pub fn finish(&mut self) {
        self.finish_beep();
    }
    pub fn analysis(&self) -> Analysis {
        let mut a = self.result.clone();
        describe(&mut a);
        a
    }
}
fn close(a: &Beep, b: &Beep) -> bool {
    a.long == b.long
        && (a.frequency_hz - b.frequency_hz).abs() < a.frequency_hz * 0.15
        && (a.duration_ms - b.duration_ms).abs() < 70.
}
fn describe(a: &mut Analysis) {
    let n = a.beeps.len();
    a.repeating_unit = (1..=n / 2).find(|unit| {
        n.is_multiple_of(*unit)
            && (0..n).all(|i| close(&a.beeps[i], &a.beeps[i % unit]))
            && a.beeps.iter().skip(*unit).enumerate().all(|(i, b)| {
                (b.silence_before_ms
                    - a.beeps[if i % unit == 0 { *unit } else { i % unit }].silence_before_ms)
                    .abs()
                    < 80.
            })
    });
    a.trend = if n >= 3
        && a.beeps
            .windows(2)
            .all(|w| w[1].frequency_hz > w[0].frequency_hz * 1.08)
    {
        "ascending"
    } else if n >= 3
        && a.beeps
            .windows(2)
            .all(|w| w[1].frequency_hz < w[0].frequency_hz * 0.92)
    {
        "descending"
    } else {
        "no consistent pitch direction"
    }
    .into();
    let mut groups: Vec<(usize, bool)> = vec![];
    for b in &a.beeps {
        if let Some(g) = groups.last_mut().filter(|g| g.1 == b.long) {
            g.0 += 1;
        } else {
            groups.push((1, b.long));
        }
    }
    let words = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    a.summary = if n > 8 {
        format!("{} tonal segments; {}. Acoustic source and physical motor behaviour remain unverified.",n,if a.repeating_unit.is_some(){"repeating structure detected"}else{"no consistent repetition"})
    } else if n == 0 {
        "No qualifying tonal beeps detected. Silence does not establish arming or a fault.".into()
    } else {
        format!("Detected {}. Meaning unknown without applicable evidence; sound alone cannot confirm arming.",groups.iter().map(|(count,long)| format!("{} {} tone{}",words.get(*count).map(|v|v.to_string()).unwrap_or_else(||count.to_string()),if *long {"long"} else {"short"},if *count==1 {""} else {"s"})).collect::<Vec<_>>().join(" followed by "))
    };
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comparison {
    pub count_difference: i64,
    pub mean_frequency_difference_hz: f32,
    pub mean_duration_difference_ms: f32,
    pub mean_interval_difference_ms: f32,
    pub similar: bool,
    pub repetition_changed: bool,
}
pub fn compare(a: &Analysis, b: &Analysis) -> Comparison {
    let mean = |v: &Analysis, f: fn(&Beep) -> f32| {
        v.beeps.iter().map(f).sum::<f32>() / v.beeps.len().max(1) as f32
    };
    let count = b.beeps.len() as i64 - a.beeps.len() as i64;
    let hz = mean(b, |v| v.frequency_hz) - mean(a, |v| v.frequency_hz);
    let duration = mean(b, |v| v.duration_ms) - mean(a, |v| v.duration_ms);
    // Leading silence reflects when the operator clicked Listen, not the beep pattern.
    let mean_interval = |v: &Analysis| {
        v.beeps
            .iter()
            .skip(1)
            .map(|b| b.silence_before_ms)
            .sum::<f32>()
            / v.beeps.len().saturating_sub(1).max(1) as f32
    };
    let interval = mean_interval(b) - mean_interval(a);
    Comparison {
        count_difference: count,
        mean_frequency_difference_hz: hz,
        mean_duration_difference_ms: duration,
        mean_interval_difference_ms: interval,
        similar: !a.beeps.is_empty()
            && count == 0
            && a.beeps.iter().zip(&b.beeps).enumerate().all(|(i, (a, b))| {
                close(a, b) && (i == 0 || (a.silence_before_ms - b.silence_before_ms).abs() < 80.)
            }),
        repetition_changed: a.repeating_unit != b.repeating_unit,
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub manufacturer: String,
    pub model: String,
    pub name: String,
    pub count: usize,
    pub minimum_hz: f32,
    pub maximum_hz: f32,
    pub short_ms: [f32; 2],
    pub long_ms: [f32; 2],
    pub repetition: String,
    pub meaning: String,
    pub source: String,
    pub verification: String,
    pub example: Analysis,
}
impl Pattern {
    pub fn matches(&self, analysis: &Analysis) -> bool {
        analysis.beeps.len() == self.count
            && compare(&self.example, analysis).similar
            && analysis.beeps.iter().all(|b| {
                let limits = if b.long { self.long_ms } else { self.short_ms };
                b.frequency_hz >= self.minimum_hz
                    && b.frequency_hz <= self.maximum_hz
                    && b.duration_ms >= limits[0]
                    && b.duration_ms <= limits[1]
            })
    }
    pub fn interpretation(&self, manufacturer: &str, model: &str, analysis: &Analysis) -> String {
        if !self.matches(analysis) {
            return "No matching pattern".into();
        }
        if self.manufacturer.eq_ignore_ascii_case(manufacturer)
            && self.model.eq_ignore_ascii_case(model)
            && ["documented", "verified"].contains(&self.verification.as_str())
            && !self.source.trim().is_empty()
        {
            format!("Recorded interpretation ({}; source: {}): {}. This does not independently confirm arming.",self.verification,self.source,self.meaning)
        } else {
            format!(
                "Similar to {} ({}). Meaning unconfirmed for this ESC.",
                self.name, self.verification
            )
        }
    }
}
pub fn wav(samples: &[f32], rate: u32) -> Result<Vec<u8>, String> {
    if !(8000..=192000).contains(&rate) {
        return Err("Invalid WAV sample rate".into());
    }
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut w = hound::WavWriter::new(
            &mut cursor,
            hound::WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .map_err(|e| e.to_string())?;
        for s in samples {
            w.write_sample(
                (if s.is_finite() { s.clamp(-1., 1.) } else { 0. } * i16::MAX as f32) as i16,
            )
            .map_err(|e| e.to_string())?;
        }
        w.finalize().map_err(|e| e.to_string())?;
    }
    Ok(cursor.into_inner())
}
/// Synthetic fixtures are generated samples; never use or require a microphone.
pub fn fixture(name: &str, rate: u32) -> Vec<f32> {
    let mut out = vec![];
    let silence =
        |v: &mut Vec<f32>, seconds: f32| v.resize(v.len() + (seconds * rate as f32) as usize, 0.);
    silence(&mut out, 0.2);
    let tones: Vec<(f32, f32)> = match name {
        "quiet-short" => vec![(16000., 0.03); 3],
        "single" => vec![(1000., 0.15)],
        "three" => vec![(1000., 0.15); 3],
        "three-long" => vec![(1000., 0.15), (1000., 0.15), (1000., 0.15), (1400., 0.6)],
        "warning" => vec![(900., 0.15); 6],
        "ascending" => vec![(700., 0.15), (1100., 0.15), (1600., 0.15)],
        "descending" => vec![(1600., 0.15), (1100., 0.15), (700., 0.15)],
        _ => vec![],
    };
    for (hz, duration) in tones {
        for n in 0..(duration * rate as f32) as usize {
            out.push(
                (if name == "quiet-short" { 0.006 } else { 0.25 })
                    * (std::f32::consts::TAU * hz * n as f32 / rate as f32).sin(),
            );
        }
        silence(&mut out, 0.18);
    }
    if ["noise", "overlap", "vibration"].contains(&name) {
        let mut seed = 42u32;
        for n in 0..rate {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed as f32 / u32::MAX as f32 - 0.5) * 0.12;
            let t = n as f32 / rate as f32;
            out.push(match name {
                "overlap" => {
                    0.2 * (std::f32::consts::TAU * 700. * t).sin()
                        + 0.2 * (std::f32::consts::TAU * 1800. * t).sin()
                }
                "vibration" => {
                    noise
                        + 0.2
                            * (std::f32::consts::TAU * 75. * t).sin()
                            * (1. + (std::f32::consts::TAU * 9. * t).sin())
                }
                _ => noise,
            });
        }
    }
    silence(&mut out, 0.3);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn analyze(name: &str, rate: u32) -> Analysis {
        let mut a = Analyzer::new(rate, Settings::default()).unwrap();
        for s in fixture(name, rate).chunks(317) {
            a.push(s);
        }
        a.finish();
        a.analysis()
    }
    #[test]
    fn synthetic_sequences_and_timing() {
        for rate in [16000, 44100, 48000] {
            for (name, count) in [
                ("single", 1),
                ("three", 3),
                ("three-long", 4),
                ("warning", 6),
            ] {
                let a = analyze(name, rate);
                assert_eq!(a.beeps.len(), count, "{name} at {rate}: {:?}", a.beeps);
                assert!((a.beeps[0].frequency_hz - 1000.).abs() < 30. || name == "warning");
                assert!((a.beeps[0].duration_ms - 150.).abs() < 60.);
                assert!((a.beeps[1.min(count - 1)].silence_before_ms - 180.).abs() < 70.);
            }
        }
    }
    #[test]
    fn noise_silence_overlap_and_vibration_are_not_beeps() {
        for name in ["noise", "silence", "overlap", "vibration"] {
            assert!(analyze(name, 48000).beeps.is_empty(), "{name}");
        }
    }
    #[test]
    fn melody_repetition_comparison() {
        let original = analyze("three", 48000);
        let mut delayed = original.clone();
        for beep in &mut delayed.beeps {
            beep.start_ms += 500.;
        }
        delayed.beeps[0].silence_before_ms += 500.;
        assert!(compare(&original, &delayed).similar);
        assert_eq!(compare(&original, &delayed).mean_interval_difference_ms, 0.);
        assert_eq!(analyze("ascending", 48000).trend, "ascending");
        assert_eq!(analyze("descending", 48000).trend, "descending");
        assert_eq!(analyze("warning", 48000).repeating_unit, Some(1));
        assert!(compare(&analyze("three", 48000), &analyze("three", 48000)).similar);
        assert!(!compare(&analyze("three", 48000), &analyze("three-long", 48000)).similar);
        assert!(analyze("three-long", 48000)
            .summary
            .contains("three short tones followed by one long tone"));
    }
    #[test]
    fn wav_round_trip_and_invalid_settings() {
        let samples = fixture("three", 48000);
        let bytes = wav(&samples, 48000).unwrap();
        let reader = hound::WavReader::new(Cursor::new(bytes)).unwrap();
        assert_eq!(reader.spec().channels, 1);
        assert_eq!(reader.len() as usize, samples.len());
        assert!(reader
            .into_samples::<i16>()
            .map(Result::unwrap)
            .any(|v| v.unsigned_abs() > 1000));
        let bad = Settings {
            tonal_fraction: f32::NAN,
            ..Default::default()
        };
        assert!(Analyzer::new(48000, bad).is_err());
        assert!(Analyzer::new(1, Settings::default()).is_err());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub settings: Settings,
    pub count: usize,
    pub score: f32,
    pub mean_confidence: f32,
    pub reason: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineReport {
    pub analysis: Analysis,
    pub settings: Settings,
    pub candidates: Vec<Candidate>,
    pub finding: String,
}
pub fn analyze(samples: &[f32], rate: u32, settings: Settings) -> Result<Analysis, String> {
    analyze_with_cancel(
        samples,
        rate,
        settings,
        &std::sync::atomic::AtomicBool::new(false),
    )
}
pub fn analyze_with_cancel(
    samples: &[f32],
    rate: u32,
    settings: Settings,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Analysis, String> {
    let mut analyzer = Analyzer::new(rate, settings)?;
    // Bound streaming work; never repeatedly shift an entire 60-second recording.
    for block in samples.chunks(4096) {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Analysis cancelled".into());
        }
        analyzer.push(block);
    }
    analyzer.finish();
    let mut analysis = analyzer.analysis();
    analysis.behaviour = Some(Box::new(behaviour::classify(
        samples,
        rate,
        &analysis,
        &behaviour::Settings::default(),
        cancelled,
    )?));
    Ok(analysis)
}
pub fn optimize(samples: &[f32], rate: u32) -> Result<OfflineReport, String> {
    optimize_with_cancel(samples, rate, &std::sync::atomic::AtomicBool::new(false))
}
pub fn optimize_with_cancel(
    samples: &[f32],
    rate: u32,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<OfflineReport, String> {
    if samples.len() > rate as usize * 61 {
        return Err("Reanalysis is limited to 60-second recordings".into());
    }
    let mut settings = vec![Settings::default()];
    for (floor, multiplier, tonality, duration) in [
        (0.0003, 1.5, 0.3, 12.),
        (0.001, 2., 0.4, 20.),
        (0.004, 3., 0.55, 40.),
        (0.01, 3.5, 0.6, 60.),
    ] {
        settings.push(Settings {
            minimum_rms: floor,
            noise_multiplier: multiplier,
            tonal_fraction: tonality,
            minimum_beep_ms: duration,
            gap_ms: 20.,
            minimum_hz: 40.,
            maximum_hz: 20000.,
            ..Settings::default()
        });
    }
    settings.push(Settings {
        gap_ms: 120.,
        ..Settings::default()
    });
    settings.push(Settings {
        gap_ms: 180.,
        minimum_rms: 0.001,
        noise_multiplier: 1.5,
        tonal_fraction: 0.3,
        ..Settings::default()
    });
    let mut candidates = vec![];
    let mut best = None;
    let mut best_score = -1.;
    for parameters in settings {
        let analysis = analyze_with_cancel(samples, rate, parameters.clone(), cancelled)?;
        let confidence = analysis.beeps.iter().map(|b| b.confidence).sum::<f32>()
            / analysis.beeps.len().max(1) as f32;
        let reliable = analysis
            .beeps
            .iter()
            .filter(|b| b.snr_db >= 6. && b.confidence >= 0.3)
            .count();
        let density = analysis.beeps.len() as f32 / (analysis.duration_ms / 1000.).max(1.);
        let continuity = analysis.beeps.iter().map(|b| b.continuity).sum::<f32>()
            / analysis.beeps.len().max(1) as f32;
        let score = ((if reliable > 0 { 1. } else { 0. }) + confidence + continuity
            - density * 0.005)
            .max(0.);
        candidates.push(Candidate {settings:parameters.clone(),count:analysis.beeps.len(),score,mean_confidence:confidence,reason:format!("{reliable} segments meet SNR/confidence checks; source and ESC meaning remain unknown")});
        if score > best_score {
            best_score = score;
            best = Some((analysis, parameters));
        }
    }
    let (analysis, settings) = best.ok_or("No supported analysis candidates")?;
    let finding=if analysis.sample_count==0 {"No input samples. Check input device and permission."} else if analysis.peak<0.0001 {"Samples reached the backend but contain digital silence or an extremely quiet input. Check the selected microphone and input gain."} else if analysis.clipped_samples>analysis.sample_count/100 {"Audio is clipping. Lower microphone gain or move it away; reanalysis cannot restore clipped samples."} else if analysis.beeps.is_empty() {"Valid audio is present but no reliable tonal segments were found across the candidate settings. Inspect playback and the spectrogram; these sounds may be brief, noisy or non-tonal."} else {"Automatic software-only analysis recovered tonal segments. Verify them by playback and the spectrogram; detected tones do not establish ESC acceptance or arming."}.into();
    Ok(OfflineReport {
        analysis,
        settings,
        candidates,
        finding,
    })
}
pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut reader = hound::WavReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    if spec.channels == 0
        || !(8000..=192000).contains(&spec.sample_rate)
        || reader.duration() > spec.sample_rate * 61
    {
        return Err("Unsupported or oversized recording".into());
    }
    let interleaved = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|v| v.map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 2f32.powi(spec.bits_per_sample as i32 - 1);
            reader
                .samples::<i32>()
                .map(|v| v.map(|v| v as f32 / scale).map_err(|e| e.to_string()))
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    Ok((
        mono_input(&interleaved, spec.channels as usize),
        spec.sample_rate,
    ))
}

/// Preserve an active channel instead of cancelling opposite-polarity microphone channels.
pub fn mono_input(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels == 0 || channels > 32 {
        return vec![];
    }
    let selected = (0..channels)
        .max_by(|a, b| {
            let energy = |ch: usize| {
                interleaved
                    .chunks_exact(channels)
                    .map(|f| if f[ch].is_finite() { f[ch].abs() } else { 0. })
                    .sum::<f32>()
            };
            energy(*a).total_cmp(&energy(*b))
        })
        .unwrap_or(0);
    interleaved
        .chunks_exact(channels)
        .map(|f| {
            if f[selected].is_finite() {
                f[selected].clamp(-1., 1.)
            } else {
                0.
            }
        })
        .collect()
}
pub fn playback_sample(
    samples: &[f32],
    input_rate: u32,
    output_rate: u32,
    frame: u64,
) -> Option<f32> {
    if input_rate == 0 || output_rate == 0 {
        return None;
    }
    let position = frame as f64 * input_rate as f64 / output_rate as f64;
    let index = position as usize;
    let a = *samples.get(index)?;
    let b = *samples.get(index + 1).unwrap_or(&a);
    let value = a + (b - a) * (position - index as f64) as f32;
    Some(if value.is_finite() {
        value.clamp(-1., 1.)
    } else {
        0.
    })
}
#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn quiet_short_high_frequency_tones_recover_without_noise_false_positives() {
        let mut samples = vec![0.; 4800];
        for _ in 0..3 {
            for i in 0..1440 {
                samples.push(0.006 * (std::f32::consts::TAU * 16000. * i as f32 / 48000.).sin());
            }
            samples.extend(vec![0.; 4800]);
        }
        let old = Settings {
            minimum_rms: 0.015,
            noise_multiplier: 3.5,
            tonal_fraction: 0.6,
            minimum_beep_ms: 60.,
            maximum_hz: 8000.,
            ..Settings::default()
        };
        assert!(analyze(&samples, 48000, old).unwrap().beeps.is_empty());
        let report = optimize(&samples, 48000).unwrap();
        assert_eq!(report.analysis.beeps.len(), 3);
        assert!(report
            .analysis
            .beeps
            .iter()
            .all(|b| b.snr_db > 6. && b.confidence > 0.3));
        assert_eq!(report.analysis.sample_count, samples.len() as u64);
        assert!(!report.analysis.spectrogram.is_empty());
        assert!(optimize(&fixture("noise", 48000), 48000)
            .unwrap()
            .analysis
            .beeps
            .is_empty());
    }
    #[test]
    fn raw_levels_channel_conversion_and_playback_are_testable_without_devices() {
        let mono = mono_input(&[0.5, -0.5, -0.5, 0.5], 2);
        assert_eq!(mono.len(), 2);
        assert!(mono.iter().all(|v| v.abs() == 0.5));
        let a = analyze(&[1.; 2048], 48000, Settings::default()).unwrap();
        assert_eq!(a.sample_count, 2048);
        assert_eq!(a.peak, 1.);
        assert_eq!(a.clipped_samples, 2048);
        assert!(a.beeps.is_empty());
        assert_eq!(playback_sample(&[0., 1.], 24000, 48000, 1), Some(0.5));
        assert_eq!(playback_sample(&[0., 1.], 24000, 48000, 4), None);
        let report = optimize(&[0.; 48000], 48000).unwrap();
        assert!(report.finding.contains("silence"));
    }
}

/// Content identifier for an observed pattern, independent of recording start silence.
/// This describes acoustic features only and never assigns ESC semantics.
pub fn fingerprint(analysis: &Analysis) -> Option<String> {
    if analysis.beeps.is_empty() {
        return None;
    }
    let mut hash = 0xcbf29ce484222325_u64;
    for (index, beep) in analysis.beeps.iter().enumerate() {
        for value in [
            (beep.frequency_hz / 100.).round() as u64,
            (beep.duration_ms / 25.).round() as u64,
            if index == 0 {
                0
            } else {
                (beep.silence_before_ms / 25.).round() as u64
            },
        ] {
            for byte in value.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
    }
    Some(format!("acoustic-{hash:016x}"))
}
