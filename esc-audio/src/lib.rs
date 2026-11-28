//! Observational acoustic measurements. A tone is never proof of ESC arming or its source.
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
            minimum_rms: 0.015,
            noise_multiplier: 3.5,
            tonal_fraction: 0.6,
            minimum_beep_ms: 60.,
            gap_ms: 45.,
            long_beep_ms: 350.,
            minimum_hz: 180.,
            maximum_hz: 8000.,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        for (value, low, high, name) in [
            (self.minimum_rms, 0.0001, 0.5, "RMS threshold"),
            (self.noise_multiplier, 1.5, 20., "Noise multiplier"),
            (self.tonal_fraction, 0.5, 0.95, "Tonal fraction"),
            (self.minimum_beep_ms, 30., 500., "Minimum tone duration"),
            (self.gap_ms, 10., 200., "Silence gap"),
            (self.long_beep_ms, 100., 2000., "Long tone threshold"),
            (self.minimum_hz, 80., 2000., "Minimum frequency"),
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
    pub start_ms: f32,
    pub duration_ms: f32,
    pub frequency_hz: f32,
    pub silence_before_ms: f32,
    pub long: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Analysis {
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
        let denominator = power[peak - 1] - 2. * power[peak] + power[peak + 1];
        let adjustment = if denominator.abs() > 1e-12 {
            (0.5 * (power[peak - 1] - power[peak + 1]) / denominator).clamp(-0.5, 0.5)
        } else {
            0.
        };
        let frequency = (peak as f32 + adjustment) * self.rate as f32 / SIZE as f32;
        let tonal = rms
            >= self
                .settings
                .minimum_rms
                .max(self.result.noise_rms * self.settings.noise_multiplier)
            && concentrated >= self.settings.tonal_fraction
            && frequency >= self.settings.minimum_hz
            && frequency <= self.settings.maximum_hz;
        self.result.rms = rms;
        self.result.dominant_hz = tonal.then_some(frequency);
        self.result.waveform = frame
            .chunks(8)
            .map(|v| v.iter().sum::<f32>() / v.len() as f32)
            .collect();
        self.result.spectrum = power
            .chunks(8)
            .map(|v| (v.iter().sum::<f32>() / total).sqrt())
            .collect();
        if !tonal {
            self.result.noise_rms = self.result.noise_rms * 0.98 + rms.min(0.1) * 0.02;
        }
        if tonal {
            if self.active.as_ref().is_some_and(|a| {
                (a.frequency / a.frames as f32 - frequency).abs() > (frequency * 0.13).max(90.)
            }) {
                self.finish_beep();
            }
            let active = self.active.get_or_insert(Active {
                start: self.offset,
                end: self.offset,
                frequency: 0.,
                frames: 0,
            });
            active.end = self.offset + SIZE as u64;
            active.frequency += frequency;
            active.frames += 1;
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
    a.summary = if n == 0 {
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
            out.push(0.25 * (std::f32::consts::TAU * hz * n as f32 / rate as f32).sin());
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
