use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub const TARGET: &str = "xtensa-esp32-espidf";
pub fn native_toolchain() -> String {
    let arch = if cfg!(target_os = "macos") {
        version("uname", &["-m"]).unwrap_or_else(|| std::env::consts::ARCH.into())
    } else {
        std::env::consts::ARCH.into()
    };
    match arch.as_str() {
        "arm64" | "aarch64" if cfg!(target_os = "macos") => "stable-aarch64-apple-darwin".into(),
        "x86_64" if cfg!(target_os = "macos") => "stable-x86_64-apple-darwin".into(),
        _ => "stable".into(),
    }
}
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned()
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Spec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}
impl Spec {
    pub fn new(program: &str, args: &[&str], cwd: &Path) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: cwd.into(),
            env: vec![],
        }
    }
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(self.args.iter().map(|arg| {
            if arg == "+stable" {
                format!("+{}", native_toolchain())
            } else {
                arg.clone()
            }
        }))
        .env("RUSTUP_TOOLCHAIN", native_toolchain())
        .current_dir(&self.cwd)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .envs(self.env.iter().cloned());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        c
    }
}
pub fn executable(program: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|p| p.join(program))
        .find(|p| p.is_file())
}
pub fn version(program: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(program).args(args).output().ok()?;
    if !o.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&o.stdout).trim().to_owned())
}
pub fn esp_toolchain() -> Option<String> {
    ["esp-lab", "esp"]
        .iter()
        .find(|t| version("rustup", &["run", t, "rustc", "--version"]).is_some())
        .map(|s| s.to_string())
}
fn clang_dir(path: &Path, depth: u8) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(path).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.file_name()
            .is_some_and(|n| n == "libclang.dylib" || n == "libclang.so")
        {
            return p.parent().map(Path::to_owned);
        }
        if p.is_dir() {
            if let Some(p) = clang_dir(&p, depth - 1) {
                return Some(p);
            }
        }
    }
    None
}
pub fn firmware_build(repo: &Path) -> Result<Spec> {
    let toolchain = esp_toolchain()
        .ok_or_else(|| anyhow!("Missing Xtensa compiler: cargo xtask setup --install-tools"))?;
    let sysroot = version(
        "rustup",
        &["run", &toolchain, "rustc", "--print", "sysroot"],
    )
    .context("Xtensa sysroot unavailable")?;
    let clang = env::var_os("LIBCLANG_PATH")
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| clang_dir(Path::new(&sysroot), 6))
        .context("Missing ESP libclang. Reinstall toolchain with espup.")?;
    Ok(firmware_spec(repo, &toolchain, &clang))
}
fn firmware_spec(repo: &Path, toolchain: &str, clang: &Path) -> Spec {
    let mut spec = Spec::new(
        "cargo",
        &[
            &format!("+{toolchain}"),
            "build",
            "-p",
            "esc-lab",
            "--target",
            TARGET,
            "--release",
            "--locked",
        ],
        repo,
    );
    spec.env
        .push(("LIBCLANG_PATH".into(), clang.to_string_lossy().into()));
    spec.env.push((
        "CARGO_TARGET_DIR".into(),
        repo.join("target").to_string_lossy().into(),
    ));
    spec
}
pub fn artifact(repo: &Path) -> PathBuf {
    repo.join("target").join(TARGET).join("release/esc-lab")
}
pub fn record_build(repo: &Path) -> Result<()> {
    let image = artifact(repo);
    validate_image(&image)?;
    let metadata = fs::metadata(&image)?;
    let stamp = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let manifest = serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"artifact":image,"built_ms":crate::store::timestamp(),"length":metadata.len(),"modified_ms":stamp});
    fs::write(
        repo.join("target/lab-last-build.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(())
}
pub fn last_build(repo: &Path) -> Result<PathBuf> {
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(repo.join("target/lab-last-build.json"))
            .context("No recorded successful build; build firmware first")?,
    )?;
    let image = artifact(repo);
    validate_image(&image)?;
    let metadata = fs::metadata(&image)?;
    let stamp = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    if manifest["length"].as_u64() != Some(metadata.len())
        || manifest["modified_ms"].as_u64() != Some(stamp)
    {
        bail!("Last-build artifact changed; rebuild or explicitly select the local image");
    }
    Ok(image)
}
pub fn validate_port(port: &str) -> Result<()> {
    if port.is_empty()
        || port.len() > 256
        || port.bytes().any(|c| c.is_ascii_control())
        || (!port.starts_with("/dev/cu.")
            && !port.starts_with("/dev/tty")
            && !port.starts_with("COM"))
    {
        bail!("Select a valid serial device path");
    }
    Ok(())
}
pub fn validate_image(path: &Path) -> Result<()> {
    let data = fs::read(path).context("Read firmware ELF")?;
    if data.len() < 52
        || &data[..4] != b"\x7fELF"
        || data[4] != 1
        || data[5] != 1
        || u16::from_le_bytes([data[18], data[19]]) != 94
    {
        bail!("Firmware must be a 32-bit little-endian Xtensa ELF (not C3/S3/raw binary)");
    }
    let marker = b"nathan-esc-protocol-v1;target=xtensa-esp32-espidf;firmware=";
    if !data.windows(marker.len()).any(|w| w == marker) {
        bail!("ELF lacks original ESP32 / Nathan protocol v1 compatibility marker");
    }
    Ok(())
}
pub fn flash(
    repo: &Path,
    port: &str,
    image: &Path,
    authorized: bool,
    physically_safe: bool,
) -> Result<Spec> {
    if !authorized || !physically_safe {
        bail!("Flashing requires explicit authorization and battery disconnected / motor unloaded confirmation");
    }
    validate_port(port)?;
    validate_image(image)?;
    Ok(Spec::new(
        "espflash",
        &[
            "flash",
            "--chip",
            "esp32",
            "--port",
            port,
            "--non-interactive",
            "--skip-update-check",
            &image.to_string_lossy(),
        ],
        repo,
    ))
}
pub fn reset(repo: &Path, port: &str, authorized: bool) -> Result<Spec> {
    if !authorized {
        bail!("Reset requires physical-safety authorization");
    }
    validate_port(port)?;
    Ok(Spec::new(
        "espflash",
        &[
            "reset",
            "--port",
            port,
            "--non-interactive",
            "--skip-update-check",
        ],
        repo,
    ))
}
#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub name: String,
    pub ready: bool,
    pub detail: String,
    pub remediation: String,
}
pub fn doctor() -> Vec<Health> {
    let native = native_toolchain();
    let checks = [
        (
            "Native Rust",
            "rustup",
            vec!["run", native.as_str(), "rustc", "--version"],
            "Install native stable Rust with rustup",
        ),
        ("Node.js", "node", vec!["--version"], "Install Node.js 22+"),
        ("npm", "npm", vec!["--version"], "Install npm with Node.js"),
        (
            "espup",
            "espup",
            vec!["--version"],
            "cargo install espup --locked",
        ),
        (
            "espflash",
            "espflash",
            vec!["--version"],
            "cargo install espflash --locked",
        ),
        (
            "ldproxy",
            "ldproxy",
            vec!["--version"],
            "cargo install ldproxy --locked",
        ),
        ("CMake", "cmake", vec!["--version"], "brew install cmake"),
        ("Ninja", "ninja", vec!["--version"], "brew install ninja"),
        (
            "Python",
            "python3",
            vec!["--version"],
            "brew install python",
        ),
        (
            "macOS SDK",
            "xcode-select",
            vec!["-p"],
            "xcode-select --install",
        ),
    ];
    let mut h: Vec<_> = checks
        .into_iter()
        .map(|(name, p, a, fix)| {
            let v = if p == "ldproxy" {
                executable(p).map(|p| format!("Installed: {}", p.display()))
            } else {
                version(p, &a)
            };
            Health {
                name: name.into(),
                ready: v.is_some(),
                detail: v
                    .unwrap_or_else(|| "Missing or unusable".into())
                    .lines()
                    .next()
                    .unwrap_or("")
                    .into(),
                remediation: fix.into(),
            }
        })
        .collect();
    h.push(Health {
        name: "Xtensa ESP32 compiler".into(),
        ready: esp_toolchain().is_some(),
        detail: esp_toolchain().unwrap_or_else(|| "Missing".into()),
        remediation: "espup install --targets esp32 --std --name esp-lab".into(),
    });
    if let Some(node) = h.iter_mut().find(|h| h.name == "Node.js") {
        let parts: Vec<u32> = node
            .detail
            .trim_start_matches('v')
            .split('.')
            .filter_map(|p| p.parse().ok())
            .collect();
        node.ready = matches!(parts.as_slice(), [major,minor,..] if *major >= 24 || (*major == 22 && *minor >= 12));
        node.remediation =
            "Install Node.js 22.12+ or 24+ and use the same native architecture for node and npm"
                .into();
    }
    let fw = firmware_build(&root());
    h.push(Health {
        name: "Firmware environment".into(),
        ready: fw.is_ok(),
        detail: fw
            .map(|_| "Xtensa + libclang available; SDK installed on first build".into())
            .unwrap_or_else(|e| e.to_string()),
        remediation: "cargo xtask setup --install-tools".into(),
    });
    let desktop_ready = h
        .iter()
        .filter(|h| ["Native Rust", "Node.js", "npm", "macOS SDK"].contains(&h.name.as_str()))
        .all(|h| h.ready);
    h.push(Health {
        name: "Desktop build readiness".into(),
        ready: desktop_ready,
        detail: if desktop_ready {
            "Native Rust, Node and macOS SDK available".into()
        } else {
            "Resolve missing desktop prerequisites above".into()
        },
        remediation: "cargo xtask setup".into(),
    });
    let firmware_ready = h
        .iter()
        .filter(|h| {
            [
                "Xtensa ESP32 compiler",
                "Firmware environment",
                "ldproxy",
                "CMake",
                "Ninja",
                "Python",
            ]
            .contains(&h.name.as_str())
        })
        .all(|h| h.ready);
    h.push(Health {
        name: "Firmware build readiness".into(),
        ready: firmware_ready,
        detail: if firmware_ready {
            "Ready; locked SDK is prepared automatically on first build".into()
        } else {
            "Resolve missing firmware prerequisites above".into()
        },
        remediation: "cargo xtask setup --install-tools".into(),
    });
    h
}
/// Run only typed, internally constructed commands. Separate process groups allow cancellation of cargo's descendants.
pub fn run(
    spec: &Spec,
    cancel: &AtomicBool,
    timeout: Duration,
    mut log: impl FnMut(String),
) -> Result<()> {
    log(format!("> {} {}", spec.program, spec.args.join(" ")));
    let mut child = spec
        .command()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Start {}", spec.program))?;
    let (tx, rx) = mpsc::sync_channel(1024);
    for stream in [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    drop(tx);
    let start = Instant::now();
    loop {
        for line in rx.try_iter().take(256) {
            log(line);
        }
        if cancel.load(Ordering::SeqCst) || start.elapsed() > timeout {
            #[cfg(unix)]
            {
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", &format!("-{}", child.id())])
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            bail!("Operation cancelled or timed out; process group terminated");
        }
        if let Some(status) = child.try_wait()? {
            let drain = Instant::now();
            while drain.elapsed() < Duration::from_millis(300) {
                match rx.recv_timeout(Duration::from_millis(10)) {
                    Ok(line) => log(line),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => (),
                }
            }
            if status.success() {
                return Ok(());
            }
            bail!("{} failed: {status}", spec.program);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_arguments_are_not_a_shell() {
        let s = Spec::new(
            "cargo",
            &["+esp-lab", "build", "--locked"],
            Path::new("/tmp"),
        );
        assert_eq!(s.args[2], "--locked");
        assert!(validate_port(";rm -rf /").is_err());
        assert!(validate_port("/dev/cu.usbserial-test").is_ok());
    }
    #[test]
    fn flash_requires_consent_and_compatible_image() {
        assert!(flash(
            Path::new("/tmp"),
            "/dev/cu.x",
            Path::new("/tmp/missing"),
            false,
            true
        )
        .is_err());
        assert!(validate_image(Path::new("/tmp/missing")).is_err());
    }
    #[test]
    fn artifact_is_target_specific() {
        assert_eq!(
            artifact(Path::new("/repo")),
            PathBuf::from("/repo/target/xtensa-esp32-espidf/release/esc-lab")
        );
    }
    #[test]
    fn subprocess_error_and_cancellation() {
        let cancel = AtomicBool::new(false);
        assert!(run(
            &Spec::new("false", &[], Path::new("/tmp")),
            &cancel,
            Duration::from_secs(2),
            |_| {}
        )
        .is_err());
        cancel.store(true, Ordering::SeqCst);
        assert!(run(
            &Spec::new("sleep", &["10"], Path::new("/tmp")),
            &cancel,
            Duration::from_secs(2),
            |_| {}
        )
        .is_err());
    }
    #[test]
    fn firmware_command_uses_xtensa_locked_and_explicit_environment() {
        let s = firmware_spec(
            Path::new("/repo"),
            "esp-lab",
            Path::new("/compiler/clang/lib"),
        );
        assert_eq!(s.program, "cargo");
        assert_eq!(
            s.args,
            vec![
                "+esp-lab",
                "build",
                "-p",
                "esc-lab",
                "--target",
                TARGET,
                "--release",
                "--locked"
            ]
        );
        assert!(s
            .env
            .contains(&("LIBCLANG_PATH".into(), "/compiler/clang/lib".into())));
        assert!(s
            .env
            .contains(&("CARGO_TARGET_DIR".into(), "/repo/target".into())));
    }
    #[test]
    fn flash_arguments_and_image_compatibility() {
        let path = std::env::temp_dir().join(format!(
            "nathan-image-{}-{}.elf",
            std::process::id(),
            crate::store::timestamp()
        ));
        let mut bytes = vec![0u8; 52];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 1;
        bytes[5] = 1;
        bytes[18] = 94;
        bytes.extend_from_slice(esc_protocol::IMAGE_MARKER.as_bytes());
        std::fs::write(&path, &bytes).unwrap();
        let s = flash(Path::new("/repo"), "/dev/cu.fake-nathan", &path, true, true).unwrap();
        assert_eq!(
            &s.args[..5],
            ["flash", "--chip", "esp32", "--port", "/dev/cu.fake-nathan"]
        );
        assert!(s.args.contains(&"--non-interactive".into()));
        assert_eq!(s.args.last().unwrap(), &path.to_string_lossy());
        bytes[18] = 243;
        std::fs::write(&path, &bytes).unwrap();
        assert!(validate_image(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
