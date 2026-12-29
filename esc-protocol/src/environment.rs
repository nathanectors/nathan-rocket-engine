use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Environment {
    pub pressure_hpa: Option<f32>,
    pub pressure_altitude_m: Option<f32>,
    pub magnetic_ut: Option<[f32; 3]>,
    pub heading_deg: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compass_status: Option<String>,
}

// BMP280 factory coefficients T1..T3 and P1..P9, little endian.
// Bosch BST-BMP280-DS001 section 3.12 and appendix 8.1.
pub fn pressure(trim: &[u8; 24], data: &[u8; 6]) -> Option<(f32, f32)> {
    let adc = |i: usize| u32::from_be_bytes([0, data[i], data[i + 1], data[i + 2]]) >> 4;
    let (p, t) = (adc(0), adc(3));
    if [p, t].contains(&0x80000) || trim.iter().all(|&v| v == 255) {
        return None;
    }
    let c = |i: usize| {
        let bytes = [trim[2 * i], trim[2 * i + 1]];
        if i == 0 || i == 3 {
            f64::from(u16::from_le_bytes(bytes))
        } else {
            f64::from(i16::from_le_bytes(bytes))
        }
    };
    if c(0) == 0. || c(3) == 0. {
        return None;
    }
    let x = f64::from(t) / 16384. - c(0) / 1024.;
    let fine = x * c(1) + x * x * c(2) / 64.;
    let a = fine / 2. - 64000.;
    let offset = a * a * c(8) / 131072. + a * c(7) / 2. + c(6) * 65536.;
    let gain = (1. + (c(5) * a * a / 524288. + c(4) * a) / 17179869184.) * c(3);
    if gain <= 0. {
        return None;
    }
    let raw = (1048576. - f64::from(p) - offset / 4096.) * 6250. / gain;
    let hpa = (raw + (c(11) * raw * raw / 2147483648. + raw * c(10) / 32768. + c(9)) / 16.) / 100.;
    if !(300.0..=1100.0).contains(&hpa) {
        return None;
    }
    Some((
        hpa as f32,
        (44330. * (1. - (hpa / 1013.25).powf(0.190295))) as f32,
    ))
}

// AK8963 ST1 through ST2, single 16-bit conversion. Map to MPU axes.
pub fn magnetic(asa: [u8; 3], data: [u8; 8], gravity: [f32; 3]) -> Option<([f32; 3], Option<f32>)> {
    if data[0] & 3 != 1 || data[7] & 0x18 != 0x10 || asa.iter().any(|&v| v == 0 || v == 255) {
        return None;
    }
    let axis = |i: usize| {
        f32::from(i16::from_le_bytes([data[1 + 2 * i], data[2 + 2 * i]]))
            * 0.15
            * (f32::from(asa[i]) + 128.)
            / 256.
    };
    let field = [axis(1), axis(0), -axis(2)];
    let [x, y, z] = gravity;
    let level = x.hypot(y) < 0.1 && (0.9..1.1).contains(&z);
    let heading = (level && field[0].hypot(field[1]) > 1.)
        .then(|| field[1].atan2(field[0]).to_degrees().rem_euclid(360.));
    Some((field, heading))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bosch_reference_and_invalid_samples() {
        let values = [
            27504i32, 26435, -1000, 36477, -10685, 3024, 2855, 140, -7, 15500, -14600, 6000,
        ];
        let mut trim = [0; 24];
        for (bytes, value) in trim.chunks_exact_mut(2).zip(values) {
            bytes.copy_from_slice(&(value as u16).to_le_bytes());
        }
        let data = [0x65, 0x5a, 0xc0, 0x7e, 0xed, 0x00];
        let (p, h) = pressure(&trim, &data).unwrap();
        assert!((p - 1006.53).abs() < 0.02 && (h - 56.).abs() < 1.);
        assert!(pressure(&[0; 24], &data).is_none());
        assert!(pressure(&trim, &[0x80, 0, 0, 0, 0, 0]).is_none());
    }
    #[test]
    fn east_and_tilt_and_overflow() {
        let read = |status, g| magnetic([128; 3], [1, 100, 0, 0, 0, 255, 255, status], g);
        let (field, h) = read(16, [0., 0., 1.]).unwrap();
        assert!((field[1] - 15.).abs() < 0.001 && field[2] > 0.);
        assert_eq!(h, Some(90.));
        assert_eq!(read(16, [1., 0., 0.]).unwrap().1, None);
        assert!(read(24, [0., 0., 1.]).is_none());
    }
}
