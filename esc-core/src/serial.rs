/// Bounded ASCII line decoder. Overlong/invalid lines are discarded in full.
pub struct LineDecoder {
    bytes: Vec<u8>,
    invalid: bool,
    limit: usize,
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
            invalid: false,
            limit: limit.min(4096),
        }
    }
    pub fn push(&mut self, byte: u8) -> Option<Result<String, &'static str>> {
        match byte {
            b'\r' | b'\n' => {
                if self.invalid {
                    self.invalid = false;
                    self.bytes.clear();
                    Some(Err("invalid or overlong ASCII line"))
                } else if self.bytes.is_empty() {
                    None
                } else {
                    let bytes = std::mem::take(&mut self.bytes);
                    Some(Ok(String::from_utf8(bytes).expect("ASCII only")))
                }
            }
            8 | 127 if !self.invalid => {
                self.bytes.pop();
                None
            }
            b'\t' | 32..=126 if !self.invalid && self.bytes.len() < self.limit => {
                self.bytes.push(byte);
                None
            }
            _ => {
                self.invalid = true;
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
}
