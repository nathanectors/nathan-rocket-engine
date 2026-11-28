use anyhow::{anyhow, bail, Result};
use lab_host::tooling::{self, Spec};
use std::{
    fs,
    hash::{Hash, Hasher},
    io,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
static CANCEL: AtomicBool = AtomicBool::new(false);
fn run(spec: Spec) -> Result<()> {
    let timeout = if spec.args.iter().any(|a| a == "dev") {
        Duration::MAX
    } else {
        Duration::from_secs(1800)
    };
    tooling::run(&spec, &CANCEL, timeout, |line| println!("{line}"))
}
fn cargo(args: &[&str]) -> Result<()> {
    let mut spec = Spec::new("cargo", &["+stable"], &tooling::root());
    spec.args.extend(args.iter().map(|s| s.to_string()));
    run(spec)
}
fn npm(args: &[&str]) -> Result<()> {
    run(Spec::new("npm", args, &tooling::root().join("desktop")))
}
fn frontend() -> Result<()> {
    let desktop = tooling::root().join("desktop");
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    fs::read(desktop.join("package-lock.json"))?.hash(&mut hash);
    tooling::version(
        "node",
        &[
            "-p",
            "process.arch + ':' + process.versions.node.split('.')[0]",
        ],
    )
    .hash(&mut hash);
    let expected = hash.finish().to_string();
    let marker = desktop.join("node_modules/.nathan-dependencies");
    if fs::read_to_string(&marker).ok().as_deref() != Some(&expected) {
        npm(&["ci", "--include=optional"])?;
        fs::write(marker, expected)?;
    }
    Ok(())
}
fn main() -> Result<()> {
    ctrlc::set_handler(|| CANCEL.store(true, Ordering::SeqCst))?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    let task = args.first().map(String::as_str).unwrap_or("doctor");
    let repo = tooling::root();
    match task {
        "doctor"|"setup"=>{
            for h in tooling::doctor(){
                println!("{} {:24} {}",if h.ready{" OK "}else{"MISS"},h.name,h.detail);
                if !h.ready { println!("     Fix: {}",h.remediation); }
            }
            for port in lab_host::device::ports().unwrap_or_default(){println!("USB: {} · {}",port.name,port.label);}
            if task=="setup" {
                if args.iter().any(|a|a=="--install-tools") {
                    println!("Install missing global Cargo tools (espup, espflash, ldproxy), native Rust and an ESP32 toolchain under Rustup? No sudo. Type INSTALL to authorize:");
                    let mut answer=String::new();io::stdin().read_line(&mut answer)?;
                    if answer.trim()!="INSTALL"{bail!("Installation not authorized");}
                    for (tool,version) in [("espup","0.19"),("espflash","4"),("ldproxy","0.3")] {
                        if tooling::executable(tool).is_none(){cargo(&["install",tool,"--version",version,"--locked"])?;}
                    }
                    let native=tooling::native_toolchain();
                    if tooling::version("rustup", &["run",&native,"rustc","--version"]).is_none() {
                        run(Spec::new("rustup", &["toolchain","install",&native,"--profile","minimal","--component","rustfmt","--component","clippy"],&repo))?;
                    }
                    if tooling::esp_toolchain().is_none(){run(Spec::new("espup",&["install","--targets","esp32","--std","--name","esp-lab"],&repo))?;}
                }
                frontend()?;
                println!("Setup checked. Missing system packages need the displayed remediation commands. Next: cargo xtask dev");
            }
        }
        "dev"=>{
            for health in tooling::doctor(){
                if !health.ready && ["Native Rust","Node.js","npm","macOS SDK"].contains(&health.name.as_str()){bail!("{}: {}",health.name,health.remediation);}
                if !health.ready {println!("Firmware-only prerequisite: {} — {}",health.name,health.remediation);}
            }
            frontend()?;npm(&["run", "tauri", "--", "dev", "--", "--locked"])?;
        }
        "build"=>{frontend()?;npm(&["run", "tauri", "--", "build", "--", "--locked"])?;}
        "test"=>{
            cargo(&["fmt","--all","--","--check"])?;
            cargo(&["test","--locked","-p","esc-diagnostics","-p","esc-audio","-p","esc-core","-p","esc-protocol","-p","lab-host","-p","xtask"])?;
            cargo(&["clippy","--locked","-p","esc-diagnostics","-p","esc-audio","-p","esc-core","-p","esc-protocol","-p","lab-host","-p","xtask","--all-targets","--","-D","warnings"])?;
            frontend()?;npm(&["run","lint"])?;npm(&["test"])?;
        }
        "firmware-build"=>{run(tooling::firmware_build(&repo)?)?;tooling::record_build(&repo)?;},
        "flash"=>{
            let value=|key:&str|args.iter().position(|a|a==key).and_then(|i|args.get(i+1)).map(String::as_str);
            let port=value("--port").ok_or_else(||anyhow!("flash --port /dev/cu... --authorize-flash --battery-disconnected"))?;
            run(tooling::flash(&repo,port,&tooling::artifact(&repo),args.iter().any(|a|a=="--authorize-flash"),args.iter().any(|a|a=="--battery-disconnected"))?)?;
        }
        "clean"=>cargo(&["clean"])?,
        _=>bail!("Commands: setup [--install-tools], doctor, dev, build, test, firmware-build, flash, clean"),
    }
    Ok(())
}
