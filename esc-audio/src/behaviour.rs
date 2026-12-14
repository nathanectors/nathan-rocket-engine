//! Deterministic acoustic candidates. No category establishes arming, RPM or safe rotation.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub window_ms: f32,
    pub minimum_rms: f32,
    pub sustained_ms: f32,
    pub continuity: f32,
    pub maximum_pitch_variation: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            window_ms: 42.,
            minimum_rms: 0.0005,
            sustained_ms: 1500.,
            continuity: 0.75,
            maximum_pitch_variation: 0.15,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        for (v, low, high) in [
            (self.window_ms, 10., 170.),
            (self.minimum_rms, 0.00001, 0.5),
            (self.sustained_ms, 500., 10000.),
            (self.continuity, 0.5, 1.),
            (self.maximum_pitch_variation, 0.01, 1.),
        ] {
            if !v.is_finite() || v < low || v > high {
                return Err("Invalid behaviour analysis window or threshold".into());
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Features {
    pub window_ms: f32,
    pub frames: usize,
    pub rms: f32,
    pub noise_rms: f32,
    pub active_fraction: f32,
    pub longest_active_ms: f32,
    pub spectral_entropy: f32,
    pub spectral_flux: f32,
    pub pitch_variation: f32,
    pub harmonic_fraction: f32,
    pub autocorrelation: f32,
    pub amplitude_variation: f32,
    pub episodes: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    pub start_ms: f32,
    pub duration_ms: f32,
    pub activity: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classification {
    pub category: String,
    pub confidence: f32,
    pub explanation: String,
    pub features: Features,
    pub timeline: Vec<Segment>,
    pub basis: String,
    pub physical_verified: bool,
    #[serde(default)]
    pub labelled_matches: Vec<String>,
}
fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len().max(1) as f32
}
fn variation(v: &[f32]) -> f32 {
    let m = mean(v);
    (mean(&v.iter().map(|x| (x - m).powi(2)).collect::<Vec<_>>())).sqrt() / m.abs().max(1e-8)
}
pub fn classify(
    samples: &[f32],
    rate: u32,
    analysis: &Analysis,
    settings: &Settings,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Classification, String> {
    settings.validate()?;
    if !(8000..=192000).contains(&rate) || samples.len() > rate as usize * 61 {
        return Err("Unsupported behaviour recording geometry".into());
    }
    let size = ((rate as f32 * settings.window_ms / 1000.) as usize)
        .next_power_of_two()
        .clamp(256, 8192);
    let hop = size / 2;
    let fft = FftPlanner::new().plan_fft_forward(size);
    let mut levels = vec![];
    let mut entropies = vec![];
    let mut pitches = vec![];
    let mut harmonics = vec![];
    let mut fluxes = vec![];
    let mut correlations = vec![];
    let mut previous = vec![0.; size / 2];
    for frame in samples.windows(size).step_by(hop) {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Analysis cancelled".into());
        }
        let center = frame
            .iter()
            .map(|v| if v.is_finite() { *v } else { 0. })
            .sum::<f32>()
            / size as f32;
        let signal: Vec<f32> = frame
            .iter()
            .map(|v| {
                if v.is_finite() {
                    v.clamp(-1., 1.) - center
                } else {
                    0.
                }
            })
            .collect();
        let energy = signal.iter().map(|v| v * v).sum::<f32>();
        levels.push((energy / size as f32).sqrt());
        let mut bins: Vec<_> = signal
            .iter()
            .enumerate()
            .map(|(i, x)| {
                Complex::new(
                    x * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (size - 1) as f32).cos()),
                    0.,
                )
            })
            .collect();
        fft.process(&mut bins);
        let mut power: Vec<f32> = bins[..size / 2].iter().map(|b| b.norm_sqr()).collect();
        power[0] = 0.;
        let total = power.iter().sum::<f32>().max(1e-12);
        let normalized: Vec<f32> = power.iter().map(|v| v / total).collect();
        entropies.push(
            -normalized
                .iter()
                .filter(|v| **v > 0.)
                .map(|v| v * v.ln())
                .sum::<f32>()
                / (size as f32 / 2.).ln(),
        );
        fluxes.push(
            normalized
                .iter()
                .zip(&previous)
                .map(|(a, b)| (a - b).max(0.))
                .sum::<f32>(),
        );
        previous = normalized;
        let peak = (1..size / 2 - 2)
            .max_by(|a, b| power[*a].total_cmp(&power[*b]))
            .unwrap_or(1);
        pitches.push(peak as f32 * rate as f32 / size as f32);
        let around = |index: usize| {
            power[index.saturating_sub(1)..=(index + 1).min(power.len() - 1)]
                .iter()
                .sum::<f32>()
        };
        let mut harmonic = 0.;
        for multiple in 2..=4 {
            if peak * multiple + 1 < power.len() {
                harmonic += around(peak * multiple);
            }
        }
        harmonics.push((harmonic / total).clamp(0., 1.));
        let lag = (rate as f32 / pitches.last().copied().unwrap_or(1.)).round() as usize;
        let corr = if (2..size / 2).contains(&lag) {
            signal[..size - lag]
                .iter()
                .zip(&signal[lag..])
                .map(|(a, b)| a * b)
                .sum::<f32>()
                / energy.max(1e-12)
        } else {
            0.
        };
        correlations.push(corr.clamp(0., 1.));
    }
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let noise = sorted.get(sorted.len() / 10).copied().unwrap_or(0.);
    // A continuous motor may fill the whole recording: do not call its entire energy background noise.
    let threshold = settings
        .minimum_rms
        .max((noise * 2.5).min(mean(&levels) * 0.5));
    let active: Vec<bool> = levels.iter().map(|v| *v >= threshold).collect();
    let selected = |v: &[f32]| {
        v.iter()
            .zip(&active)
            .filter(|(_, a)| **a)
            .map(|(v, _)| *v)
            .collect::<Vec<_>>()
    };
    let mut timeline: Vec<Segment> = vec![];
    let mut longest = 0.;
    let mut episodes = 0;
    let step_ms = hop as f32 * 1000. / rate as f32;
    for (i, on) in active.iter().enumerate() {
        let kind = if *on { "acoustic activity" } else { "quiet" };
        if let Some(segment) = timeline.last_mut().filter(|s| s.activity == kind) {
            segment.duration_ms += step_ms;
        } else {
            timeline.push(Segment {
                start_ms: i as f32 * step_ms,
                duration_ms: step_ms,
                activity: kind.into(),
            });
            if *on {
                episodes += 1;
            }
        }
        if *on {
            longest = f32::max(longest, timeline.last().unwrap().duration_ms);
        }
    }
    let features = Features {
        window_ms: size as f32 * 1000. / rate as f32,
        frames: levels.len(),
        rms: analysis.recording_rms,
        noise_rms: noise,
        active_fraction: active.iter().filter(|a| **a).count() as f32 / active.len().max(1) as f32,
        longest_active_ms: longest,
        spectral_entropy: mean(&selected(&entropies)),
        spectral_flux: mean(&selected(&fluxes)),
        pitch_variation: variation(&selected(&pitches)),
        harmonic_fraction: mean(&selected(&harmonics)),
        autocorrelation: mean(&selected(&correlations)),
        amplitude_variation: variation(&levels),
        episodes,
    };
    if levels.is_empty() {
        return Ok(Classification {category:"unknown_acoustic_activity".into(),confidence:0.,explanation:"Not enough input samples for one configured analysis window. No conclusion about silence or motor behaviour is possible.".into(),features,timeline:vec![],basis:"insufficient samples".into(),physical_verified:false,labelled_matches:vec![]});
    }
    let short_tones = analysis.beeps.iter().all(|b| b.duration_ms < 1200.);
    let (category, confidence, explanation) = if analysis.peak < settings.minimum_rms
        || active.iter().all(|a| !*a)
    {
        (
            "silence",
            0.9,
            "No activity above the configured acoustic floor",
        )
    } else if features.spectral_entropy > 0.8 && features.spectral_flux < 0.65 {
        (
            "background_noise",
            0.7,
            "Broadband energy without stable harmonic structure",
        )
    } else if longest >= settings.sustained_ms
        && features.active_fraction >= settings.continuity
        && features.harmonic_fraction > 0.08
        && features.autocorrelation > 0.5
        && features.pitch_variation < settings.maximum_pitch_variation
    {
        ("possible_sustained_rotation",0.65,"Sustained periodic harmonic activity; another sound source can produce the same features")
    } else if longest >= settings.sustained_ms
        && features.spectral_entropy < 0.6
        && features.pitch_variation < settings.maximum_pitch_variation
    {
        (
            "sustained_tonal_activity",
            0.7,
            "Continuous tonal activity without sufficient evidence of motor rotation",
        )
    } else if analysis.beeps.len() >= 3
        && ["ascending", "descending"].contains(&analysis.trend.as_str())
        && short_tones
    {
        (
            "startup_melody",
            0.65,
            "Sequential changing pitches; startup meaning and source are unconfirmed",
        )
    } else if episodes >= 3
        && longest < 450.
        && features.amplitude_variation > 0.7
        && features.harmonic_fraction > 0.05
    {
        (
            "possible_twitching",
            0.45,
            "Intermittent periodic bursts; tapping or another source may look similar",
        )
    } else if analysis.beeps.len() >= 2
        && analysis.repeating_unit.is_some()
        && short_tones
        && analysis
            .beeps
            .iter()
            .skip(1)
            .all(|b| b.silence_before_ms >= 70.)
    {
        (
            "repeating_beep_pattern",
            0.75,
            "Separated repeating tonal events; no ESC code assigned",
        )
    } else if analysis.beeps.len() == 1 && short_tones && features.active_fraction < 0.75 {
        (
            "isolated_tonal_beep",
            0.7,
            "One separated short tonal event",
        )
    } else if features.amplitude_variation > 0.5
        && (features.spectral_flux > 0.12 || features.pitch_variation > 0.2)
    {
        (
            "irregular_vibration",
            0.5,
            "Nonstationary amplitude and changing spectral structure",
        )
    } else {
        (
            "unknown_acoustic_activity",
            0.3,
            "Features do not distinguish beeping, vibration or rotation reliably",
        )
    };
    // Keep a bounded, chronological visual summary, not hundreds of textual beep descriptions.
    if timeline.len() > 256 {
        timeline.truncate(256);
    }
    Ok(Classification {category:category.into(),confidence,explanation:format!("{explanation}. Sound does not establish arming, measured RPM or safe operation."),features,timeline,basis:"deterministic STFT, entropy, flux, harmonic structure, autocorrelation and temporal continuity".into(),physical_verified:false,labelled_matches:vec![]})
}
/// Local examples refine similarity suggestions, never physical truth or controller commands.
pub fn learn(result: &mut Classification, examples: &[(String, String, Features)]) {
    if result.category == "silence" {
        return;
    }
    let vector = |f: &Features| {
        [
            f.active_fraction,
            f.spectral_entropy,
            f.spectral_flux,
            f.pitch_variation.min(2.) / 2.,
            f.harmonic_fraction,
            f.autocorrelation,
            (f.longest_active_ms / 5000.).min(1.),
        ]
    };
    let query = vector(&result.features);
    let mut matches: Vec<_> = examples
        .iter()
        .filter_map(|(id, label, features)| {
            let distance = query
                .iter()
                .zip(vector(features))
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>()
                .sqrt();
            (distance < 0.35).then_some((distance, id, label))
        })
        .collect();
    matches.sort_by(|a, b| a.0.total_cmp(&b.0));
    result.labelled_matches = matches
        .iter()
        .take(3)
        .map(|(_, id, label)| format!("{id}: operator-labelled {label}"))
        .collect();
    // Two concordant close examples can refine an acoustic candidate, never physical truth.
    if matches.len() >= 2 && matches[0].2 == matches[1].2 {
        let category = match matches[0].2.as_str() {
            "beeping" => "repeating_beep_pattern",
            "twitching" => "possible_twitching",
            "smooth_rotation" => "possible_sustained_rotation",
            "background_noise" => "background_noise",
            _ => "unknown_acoustic_activity",
        };
        result.category = category.into();
        result.confidence = result.confidence.min(0.6);
        result.explanation="Acoustic candidate refined by two similar locally labelled examples. Labels can be mistaken; independent rotation, arming and safety remain unverified.".into();
    }
    if !matches.is_empty() {
        result.basis.push_str("; nearest local labelled examples shown separately (operator labels, not verified measurements)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separated_tones_noise_and_melodies_are_not_rotation() {
        for (fixture_name, expected) in [
            ("silence", "silence"),
            ("noise", "background_noise"),
            ("single", "isolated_tonal_beep"),
            ("three", "repeating_beep_pattern"),
            ("ascending", "startup_melody"),
        ] {
            let result = analyze(
                &fixture(fixture_name, 48000),
                48000,
                super::super::Settings::default(),
            )
            .unwrap();
            let classification = result.behaviour.unwrap();
            assert_eq!(
                classification.category, expected,
                "{fixture_name}: {:?}",
                classification.features
            );
            assert!(!classification.physical_verified);
        }
    }
    #[test]
    fn continuous_harmonics_and_dropouts_do_not_become_hundreds_of_beeps() {
        let samples: Vec<f32> = (0..48000 * 3)
            .map(|n| {
                let t = n as f32 / 48000.;
                let envelope = if n % 24000 < 480 { 0. } else { 1. };
                envelope
                    * (0.15 * (std::f32::consts::TAU * 400. * t).sin()
                        + 0.08 * (std::f32::consts::TAU * 800. * t).sin())
            })
            .collect();
        let report = optimize(&samples, 48000).unwrap();
        assert!(
            report.analysis.beeps.len() <= 2,
            "{} segments",
            report.analysis.beeps.len()
        );
        let behaviour = report.analysis.behaviour.unwrap();
        assert_eq!(
            behaviour.category, "possible_sustained_rotation",
            "{:?}",
            behaviour.features
        );
        assert!(behaviour.confidence < 0.8);
        assert!(!behaviour.physical_verified);
        assert!(behaviour.explanation.contains("measured RPM"));
    }
    #[test]
    fn windows_validation_cancellation_and_labels_are_bounded() {
        let cancel = std::sync::atomic::AtomicBool::new(true);
        assert!(classify(
            &vec![0.; 48000],
            48000,
            &Analysis::default(),
            &Settings::default(),
            &cancel
        )
        .is_err());
        assert!(Settings {
            window_ms: f32::NAN,
            ..Settings::default()
        }
        .validate()
        .is_err());
        let mut result = analyze(
            &fixture("three", 48000),
            48000,
            super::super::Settings::default(),
        )
        .unwrap()
        .behaviour
        .unwrap();
        let features = result.features.clone();
        learn(
            &mut result,
            &[("local-example".into(), "beeping".into(), features)],
        );
        assert_eq!(result.labelled_matches.len(), 1);
        assert!(!result.physical_verified);
    }
    #[test]
    fn intermittent_harmonics_are_only_a_twitch_candidate_and_short_input_is_inconclusive() {
        let mut samples = vec![0.; 24000];
        for _ in 0..4 {
            for n in 0..4800 {
                let phase = std::f32::consts::TAU * 400. * n as f32 / 48000.;
                samples.push(0.15 * phase.sin() + 0.08 * (phase * 2.).sin());
            }
            samples.extend(vec![0.; 24000]);
        }
        let result = analyze(&samples, 48000, super::super::Settings::default())
            .unwrap()
            .behaviour
            .unwrap();
        assert_eq!(result.category, "possible_twitching");
        assert!(!result.physical_verified);
        let short = analyze(&vec![0.01; 512], 48000, super::super::Settings::default())
            .unwrap()
            .behaviour
            .unwrap();
        assert_eq!(short.category, "unknown_acoustic_activity");
        assert_eq!(short.confidence, 0.);
    }
}
