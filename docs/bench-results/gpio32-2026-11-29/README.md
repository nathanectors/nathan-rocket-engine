# Physical GPIO32 loopback bench — 29 November 2026

The operator explicitly confirmed ESC battery and ESC signal disconnection and GPIO25-to-GPIO32 wiring, and authorized USB connection, firmware flashing and repeated isolated tests. The production desktop Rust backend flashed the GPIO32 image and reconnected disarmed with signal OFF. The runner stopped on failure and attempted three consecutive fixed 15-point sweeps.

**Result: 3/3 complete sweeps passed; 45/45 captured test points passed.** Each run finished Disarmed, normal signal OFF and isolated output OFF. All three snapshots report zero rejected serial frames, missing pulses, interruptions, invalid edges and dropped capture edges. Disabled-interval checks passed. The 50 Hz / 1000 µs point captured 50.000 Hz and 1000.0625 µs in every sweep. Full indexed measurements, firmware capabilities and final state are in [run 1](run-1.json), [run 2](run-2.json) and [run 3](run-3.json). ELF hashes identify the flashed working-tree image more precisely than its unchanged Git commit metadata.

These are physical MCPWM edge captures through the jumper, not simulated results or LEDC readback. Capture and LEDC share the MCU clock. They do not measure voltage, independently calibrate absolute time, or establish ESC acceptance, physical arming, motor rotation or loaded operation. The ESC remained disconnected. No motor throttle or calibration experiment was performed.

The macOS app bundle was launched after the runner disconnected. Native window interactions were not automated; the Setup update/port-selection interface was exercised through the browser against a simulated connected old-firmware snapshot, including both macOS CP2102 port names.
