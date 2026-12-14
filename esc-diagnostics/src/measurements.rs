//! Import normalized measurement CSV or timestamped digital edges. No acquisition or actuation.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Import {
    pub source: String,
    pub clock: String,
    pub observations: Vec<Observation>,
    pub notes: Vec<String>,
    pub alarm: bool,
}
pub fn csv(text: &str, source: &str) -> Result<Import, String> {
    if text.len() > 5_000_000 || source.trim().is_empty() || source.len() > 500 {
        return Err("Choose a bounded CSV file and identifiable source".into());
    }
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or("Empty measurement file")?;
    let fields: Vec<_> = header.split(',').map(str::trim).collect();
    let mut result = Import {
        source: source.into(),
        clock: "external capture clock; alignment with host not established".into(),
        observations: vec![],
        notes: vec![],
        alarm: false,
    };
    if fields.len() == 2 && ["time_s", "Time [s]"].contains(&fields[0]) {
        let mapped = fields[1].eq_ignore_ascii_case("GPIO25");
        let mut edges = vec![];
        for line in lines.take(100_001) {
            if edges.len() == 100_000 {
                return Err("Edge capture exceeds 100000 rows".into());
            }
            let v: Vec<_> = line.split(',').map(str::trim).collect();
            if v.len() != 2 {
                return Err("Expected time and one digital channel".into());
            }
            let time: f64 = v[0].parse().map_err(|_| "Invalid edge time")?;
            let level: u8 = v[1].parse().map_err(|_| "Digital levels must be 0 or 1")?;
            if !time.is_finite()
                || time < 0.
                || level > 1
                || edges.last().is_some_and(|(t, _): &(f64, u8)| time <= *t)
            {
                return Err("Digital edges need finite increasing times and binary levels".into());
            }
            edges.push((time, level));
        }
        let mut rises = vec![];
        let mut widths = vec![];
        let mut high = None;
        let mut previous = None;
        for (time, level) in edges {
            if previous == Some(level) {
                continue;
            }
            previous = Some(level);
            if level == 1 {
                rises.push(time);
                high = Some(time);
            } else if let Some(start) = high.take() {
                widths.push((time - start) * 1_000_000.);
            }
        }
        let frequencies: Vec<_> = rises
            .windows(2)
            .filter_map(|w| (w[1] > w[0]).then_some(1. / (w[1] - w[0])))
            .collect();
        if widths.len() < 3 || frequencies.len() < 2 {
            return Err("Capture at least three complete PWM pulses".into());
        }
        if widths
            .iter()
            .chain(frequencies.iter())
            .any(|value| !value.is_finite() || *value <= 0.)
        {
            return Err(
                "Capture geometry must produce finite positive pulse widths and frequencies".into(),
            );
        }
        let stable = |v: &[f64], tolerance: f64| {
            v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - v.iter().copied().fold(f64::INFINITY, f64::min)
                <= tolerance
        };
        let valid = stable(&widths, 3.) && stable(&frequencies, 1.);
        for (quantity, mut values, unit) in [
            ("pwm_frequency", frequencies, "Hz"),
            ("pwm_pulse", widths, "us"),
        ] {
            values.sort_by(f64::total_cmp);
            result.observations.push(Observation::Measurement {
                quantity: quantity.into(),
                value: values[values.len() / 2],
                unit: unit.into(),
                sensor: format!("{source}; channel {}", fields[1]),
                independent: mapped && valid,
            });
        }
        result.notes.push(if mapped {"Capture channel explicitly labelled GPIO25"}else{"Unmapped channel: rename the probed GPIO25 channel before import or document the independent probe check; no GPIO25 verification inferred"}.into());
        if !valid {
            result.notes.push("Pulse/frequency variation exceeds consistency tolerance; median values do not establish a stable output".into());
        }
    } else {
        if fields != ["offset_ms", "quantity", "value", "unit", "source"] {
            return Err("Use time_s,GPIO25 digital edges or offset_ms,quantity,value,unit,source measurements".into());
        }
        for (index, line) in lines.enumerate() {
            if index >= 1000 {
                return Err("Import at most 1000 measurement rows".into());
            }
            let v: Vec<_> = line.split(',').map(str::trim).collect();
            if v.len() != 5 {
                return Err(
                    "Expected five measurement columns; quoted fields are not supported".into(),
                );
            }
            let time: f64 = v[0].parse().map_err(|_| "Invalid measurement offset")?;
            let value: f64 = v[2].parse().map_err(|_| "Invalid measurement value")?;
            if !time.is_finite() || time < 0. || !value.is_finite() || v[4].is_empty() {
                return Err(
                    "Measurements need finite values, times and an instrument source".into(),
                );
            }
            let unit = match v[1] {
                "pwm_frequency" => "Hz",
                "pwm_pulse" => "us",
                "signal_voltage" | "battery_voltage" => "V",
                "rpm" => "RPM",
                "motor_current" => "A",
                "esc_temperature" | "motor_temperature" => "C",
                "alarm" => "bool",
                _ => return Err("Unsupported measurement quantity".into()),
            };
            if v[3] != unit {
                return Err(format!("{} requires unit {unit}", v[1]));
            }
            result.alarm |= v[1] == "alarm" && value != 0.;
            result.observations.push(Observation::Measurement {
                quantity: v[1].into(),
                value,
                unit: unit.into(),
                sensor: format!("{}: {} @ {} ms (external)", source, v[4], time),
                independent: true,
            });
        }
    }
    if result.observations.is_empty() {
        return Err("No usable measurements".into());
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn digital_edges_are_measurements_and_require_identifiable_probe_mapping() {
        let mut csv_text = "time_s,GPIO25\n0,0\n".to_string();
        for n in 0..5 {
            let t = n as f64 * 0.02 + 0.001;
            csv_text.push_str(&format!("{t},1\n{},0\n", t + 0.001));
        }
        let imported = csv(&csv_text, "logic analyser.csv").unwrap();
        assert_eq!(imported.observations.len(), 2);
        assert!(imported.observations.iter().all(|o| matches!(
            o,
            Observation::Measurement {
                independent: true,
                ..
            }
        )));
        let unmapped = csv(&csv_text.replace("GPIO25", "Channel 0"), "capture.csv").unwrap();
        assert!(unmapped.observations.iter().all(|o| matches!(
            o,
            Observation::Measurement {
                independent: false,
                ..
            }
        )));
    }
    #[test]
    fn malformed_units_nonfinite_values_and_instrument_alarms() {
        assert!(csv(
            "offset_ms,quantity,value,unit,source\n0,rpm,NaN,RPM,test",
            "x"
        )
        .is_err());
        assert!(csv(
            "offset_ms,quantity,value,unit,source\n0,rpm,100,V,test",
            "x"
        )
        .is_err());
        assert!(
            csv(
                "offset_ms,quantity,value,unit,source\n0,alarm,1,bool,over-current comparator",
                "current.csv"
            )
            .unwrap()
            .alarm
        );
    }
}
