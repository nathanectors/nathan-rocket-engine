use crate::pwm::Pwm;
use anyhow::Result;
use esc_core::{serial::LineDecoder, Esc};
use esp_idf_hal::{
    gpio::{AnyIOPin, Gpio1, Gpio3},
    uart::{config::Config, UartDriver, UART0},
};
use std::collections::VecDeque;

pub struct Console {
    uart: UartDriver<'static>,
    lines: LineDecoder,
    tx: VecDeque<u8>,
    pub dropped_reports: u64,
}
impl Console {
    pub fn new(uart: UART0, tx: Gpio1, rx: Gpio3) -> Result<Self> {
        let config = Config {
            tx_fifo_size: 0,
            rx_fifo_size: 1024,
            queue_size: 0,
            ..Default::default()
        };
        let uart = UartDriver::new(uart, tx, rx, None::<AnyIOPin>, None::<AnyIOPin>, &config)?;
        Ok(Self {
            uart,
            lines: LineDecoder::with_limit(esc_protocol::MAX_LINE),
            tx: VecDeque::with_capacity(8192),
            dropped_reports: 0,
        })
    }
    pub fn read_byte(&mut self) -> Result<Option<Result<String, &'static str>>> {
        let mut byte = [0];
        match self.uart.read(&mut byte, 0) {
            Ok(0) => Ok(None),
            Ok(_) => Ok(self.lines.push(byte[0])),
            Err(e) if e.code() == esp_idf_sys::ESP_ERR_TIMEOUT => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn report(&mut self, now: u64, esc: &Esc, pwm: &Pwm, message: &str) {
        let c = esc.config();
        let report=format!("t={now}ms state={:?} mode={:?} selected={} signal={} min={} max={} neutral={} stop={} test={}..{} pending={:?} heartbeat={}ms freq={}Hz resolution=16 duty={}/65536 ({:.4}%) pulse={}us ramp={} dropped={} | {}\r\n",
            esc.state(),c.mode,c.selected,esc.signal(),c.min,c.max,c.neutral,c.stop(),c.test_min,c.test_max,esc.pending_range(),c.heartbeat_ms,pwm.frequency(),pwm.duty(),pwm.duty() as f64/65536.0*100.0,esc.pulse(),esc.ramping(),self.dropped_reports,message);
        if self.tx.len() + report.len() <= 8192 {
            self.tx.extend(report.bytes());
        } else {
            self.dropped_reports += 1;
        }
    }
    pub fn json(&mut self, response: &esc_protocol::Response) {
        if let Ok(report) = esc_protocol::encode(response) {
            if self.tx.len() + report.len() <= 8192 {
                self.tx.extend(report.bytes());
            } else {
                self.dropped_reports += 1;
            }
        }
    }
    pub fn flush_nonblocking(&mut self) -> Result<()> {
        let (bytes, _) = self.tx.as_slices();
        if !bytes.is_empty() {
            let n = self.uart.write_nb(&bytes[..bytes.len().min(128)])?;
            self.tx.drain(..n);
        }
        Ok(())
    }
}
