//! GPIO32 hardware timestamps. MCPWM capture API checked against installed ESP-IDF 5.3.3.
#![allow(unsafe_code)]
use anyhow::{bail, Result};
use esc_core::pwm_test::Edge;
use esp_idf_hal::gpio::Gpio32;
use esp_idf_sys::*;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
const N: usize = 256;
// Single ISR producer, main-loop consumer. Publish complete slots with release/acquire;
// no allocation, locks, formatting or blocking FreeRTOS calls in the interrupt.
struct Queue {
    ticks: [AtomicU32; N],
    levels: [AtomicU32; N],
    write: AtomicUsize,
    read: AtomicUsize,
    dropped: AtomicU32,
}
static QUEUE: Queue = Queue {
    ticks: [const { AtomicU32::new(0) }; N],
    levels: [const { AtomicU32::new(0) }; N],
    write: AtomicUsize::new(0),
    read: AtomicUsize::new(0),
    dropped: AtomicU32::new(0),
};
unsafe extern "C" fn on_edge(
    _: mcpwm_cap_channel_handle_t,
    event: *const mcpwm_capture_event_data_t,
    _: *mut core::ffi::c_void,
) -> bool {
    if event.is_null() {
        return false;
    }
    let event = unsafe { &*event };
    let write = QUEUE.write.load(Ordering::Relaxed);
    let next = (write + 1) % N;
    if next == QUEUE.read.load(Ordering::Acquire) {
        QUEUE.dropped.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    QUEUE.ticks[write].store(event.cap_value, Ordering::Relaxed);
    QUEUE.levels[write].store(
        u32::from(event.cap_edge == mcpwm_capture_edge_t_MCPWM_CAP_EDGE_POS),
        Ordering::Relaxed,
    );
    QUEUE.write.store(next, Ordering::Release);
    false
}
fn check(code: i32) -> Result<()> {
    if code != ESP_OK {
        bail!("MCPWM capture SDK error {code}");
    }
    Ok(())
}
pub struct Capture {
    timer: mcpwm_cap_timer_handle_t,
    channel: mcpwm_cap_channel_handle_t,
    pub hz: u32,
    _pin: Gpio32,
    enabled: bool,
}
impl Capture {
    pub fn new(pin: Gpio32) -> Result<Self> {
        let mut capture = Self {
            timer: core::ptr::null_mut(),
            channel: core::ptr::null_mut(),
            hz: 0,
            _pin: pin,
            enabled: false,
        };
        let config = mcpwm_capture_timer_config_t {
            group_id: 0,
            clk_src: soc_periph_mcpwm_capture_clk_src_t_MCPWM_CAPTURE_CLK_SRC_APB,
            resolution_hz: 0,
        };
        unsafe {
            check(mcpwm_new_capture_timer(&config, &mut capture.timer))?;
            let mut channel = mcpwm_capture_channel_config_t {
                gpio_num: 32,
                prescale: 1,
                ..Default::default()
            };
            channel.flags.set_pos_edge(1);
            channel.flags.set_neg_edge(1);
            // GPIO32 is used only as an input. Internal pulls and loop-back routing remain disabled.
            check(mcpwm_new_capture_channel(
                capture.timer,
                &channel,
                &mut capture.channel,
            ))?;
            check(mcpwm_capture_channel_register_event_callbacks(
                capture.channel,
                &mcpwm_capture_event_callbacks_t {
                    on_cap: Some(on_edge),
                },
                core::ptr::null_mut(),
            ))?;
            check(mcpwm_capture_timer_get_resolution(
                capture.timer,
                &mut capture.hz,
            ))?;
            check(mcpwm_capture_timer_enable(capture.timer))?;
            check(mcpwm_capture_timer_start(capture.timer))?;
        }
        Ok(capture)
    }
    pub fn start(&mut self) -> Result<()> {
        self.clear();
        if !self.enabled {
            check(unsafe { mcpwm_capture_channel_enable(self.channel) })?;
            self.enabled = true;
        }
        Ok(())
    }
    pub fn stop(&mut self) -> Result<()> {
        if self.enabled {
            check(unsafe { mcpwm_capture_channel_disable(self.channel) })?;
            self.enabled = false;
        }
        Ok(())
    }
    pub fn high(&self) -> bool {
        unsafe { gpio_get_level(32) != 0 }
    }
    pub fn pop(&self) -> Option<Edge> {
        let read = QUEUE.read.load(Ordering::Relaxed);
        if read == QUEUE.write.load(Ordering::Acquire) {
            return None;
        }
        let edge = Edge {
            ticks: QUEUE.ticks[read].load(Ordering::Relaxed),
            high: QUEUE.levels[read].load(Ordering::Relaxed) != 0,
        };
        QUEUE.read.store((read + 1) % N, Ordering::Release);
        Some(edge)
    }
    pub fn clear(&self) {
        for _ in 0..N {
            if self.pop().is_none() {
                break;
            }
        }
        QUEUE.dropped.store(0, Ordering::Relaxed);
    }
    pub fn dropped(&self) -> u32 {
        QUEUE.dropped.load(Ordering::Relaxed)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Also cleans up partially initialized SDK resources if capability setup fails.
        let _ = self.stop();
        unsafe {
            if !self.channel.is_null() {
                let _ = mcpwm_del_capture_channel(self.channel);
            }
            if !self.timer.is_null() {
                let _ = mcpwm_capture_timer_stop(self.timer);
                let _ = mcpwm_capture_timer_disable(self.timer);
                let _ = mcpwm_del_capture_timer(self.timer);
            }
        }
    }
}
