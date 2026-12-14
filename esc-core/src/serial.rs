/// Bounded line decoding. Invalid/overlong frames are discarded through the terminator.
/// Legacy command input is ASCII; desktop NDJSON reception also supports valid UTF-8.
pub struct LineDecoder {
    bytes: Vec<u8>,
    invalid: Option<&'static str>,
    limit: usize,
    utf8: bool,
}
impl Default for LineDecoder {
    fn default() -> Self {
        Self::with_limit(96)
    }
}
impl LineDecoder {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            invalid: None,
            limit: limit.min(4096),
            utf8: false,
        }
    }
    pub fn with_utf8_limit(limit: usize) -> Self {
        Self {
            utf8: true,
            ..Self::with_limit(limit)
        }
    }
    pub fn push(&mut self, byte: u8) -> Option<Result<String, &'static str>> {
        match byte {
            b'\r' | b'\n' => {
                if let Some(reason) = self.invalid.take() {
                    self.bytes.clear();
                    Some(Err(reason))
                } else if self.bytes.is_empty() {
                    None
                } else {
                    Some(
                        String::from_utf8(std::mem::take(&mut self.bytes))
                            .map_err(|_| "invalid UTF-8 serial frame"),
                    )
                }
            }
            _ if self.invalid.is_some() => None,
            8 | 127 if !self.utf8 => {
                self.bytes.pop();
                None
            }
            b'\t' | 32..=126 | 128..=255 if byte < 128 || self.utf8 => {
                if self.bytes.len() < self.limit {
                    self.bytes.push(byte);
                } else {
                    self.invalid = Some("serial frame exceeds byte limit");
                }
                None
            }
            _ => {
                self.invalid = Some(if byte >= 128 {
                    "non-ASCII byte in ASCII serial frame"
                } else {
                    "invalid control byte in serial frame"
                });
                None
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_lines_crlf_and_recovery() {
        let mut d = LineDecoder::default();
        for b in [b'X'; 97] {
            assert!(d.push(b).is_none());
        }
        assert!(d.push(b'\n').unwrap().is_err());
        for b in b"STOP" {
            assert!(d.push(*b).is_none());
        }
        assert_eq!(d.push(b'\r'), Some(Ok("STOP".into())));
        assert_eq!(d.push(b'\n'), None);
        d.push(255);
        assert!(d.push(b'\n').unwrap().is_err());
    }
    #[test]
    fn utf8_survives_arbitrary_byte_boundaries_and_limits_count_bytes() {
        let line = "{\"message\":\"GPIO25–GPIO34 · 1000 µs 🚀\"}";
        let mut decoder = LineDecoder::with_utf8_limit(4096);
        for byte in line.bytes() {
            assert!(decoder.push(byte).is_none());
        }
        assert_eq!(decoder.push(b'\n'), Some(Ok(line.into())));
        let mut bounded = LineDecoder::with_utf8_limit(1);
        for byte in "µ".bytes() {
            bounded.push(byte);
        }
        assert_eq!(
            bounded.push(b'\n'),
            Some(Err("serial frame exceeds byte limit"))
        );
    }
    #[test]
    fn invalid_utf8_controls_and_overlong_frames_resynchronize_without_editing_json() {
        let mut decoder = LineDecoder::with_utf8_limit(16);
        for invalid in [
            vec![0xff, b'\n'],
            vec![0xc3, b'\n'],
            vec![b'a', 8, b'\n'],
            vec![b'X'; 17].into_iter().chain([b'\n']).collect(),
        ] {
            let rejected: Vec<_> = invalid
                .into_iter()
                .filter_map(|b| decoder.push(b))
                .collect();
            assert_eq!(rejected.len(), 1);
            assert!(rejected[0].is_err());
            for b in b"{}\r\n" {
                if let Some(line) = decoder.push(*b) {
                    assert_eq!(line, Ok("{}".into()));
                }
            }
        }
    }
}
