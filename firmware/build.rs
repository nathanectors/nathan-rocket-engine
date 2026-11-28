use std::{
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
fn main() {
    assert_eq!(
        std::env::var("TARGET").as_deref(),
        Ok("xtensa-esp32-espidf"),
        "Firmware supports original ESP32 only"
    );
    assert_eq!(
        std::env::var("MCU").as_deref(),
        Ok("esp32"),
        "MCU must be original ESP32"
    );
    embuild::espidf::sysenv::output();
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-changed=../.git/refs");
    let git = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "uncommitted".into());
    println!("cargo:rustc-env=ESC_GIT_COMMIT={git}");
    println!(
        "cargo:rustc-env=ESC_BUILD_TIMESTAMP={}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    );
}
