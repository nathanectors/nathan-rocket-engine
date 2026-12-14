fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("Usage: inspect recording.wav")?;
    let (samples, rate) = esc_audio::decode_wav(&std::fs::read(path)?)?;
    let report = esc_audio::optimize(&samples, rate)?;
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"behaviour":report.analysis.behaviour,"finding":report.finding,"samples":report.analysis.sample_count,"rms":report.analysis.recording_rms,"peak":report.analysis.peak,"settings":report.settings,"candidates":report.candidates,"beeps":report.analysis.beeps})
        )?
    );
    Ok(())
}
