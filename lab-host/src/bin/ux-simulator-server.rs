//! Loopback-only browser-test adapter. No physical port, firmware job, or shell endpoint exists.
use anyhow::{bail, Result};
use lab_host::{
    laboratory::Laboratory,
    workflow::{Control, Review, Step},
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};
fn dispatch(lab: &mut Laboratory, cmd: &str, args: Value) -> Result<Value> {
    match cmd {
        "reset_test" => {
            lab.disconnect()?;
            let root = std::env::temp_dir().join(format!(
                "nathan-ui-{}-{}",
                std::process::id(),
                lab_host::store::timestamp()
            ));
            *lab = Laboratory::new(root)?;
            return Ok(json!(true));
        }
        "restart_test" => {
            let root = lab.store.root.clone();
            lab.disconnect()?;
            *lab = Laboratory::new(root)?;
            lab.restore_startup(false)?;
        }
        "workflow_select" => {
            return Ok(serde_json::to_value(
                lab.select_profile(args["name"].as_str().unwrap_or(""))?,
            )?)
        }
        "workflow_inspect" => {
            let config = serde_json::from_value(args["config"].clone())?;
            let mut inspection = lab.inspect_settings(
                config,
                args["simulationExtended"].as_bool().unwrap_or(false),
            )?;
            if !args["review"].is_null() {
                inspection.review = Some(lab.review_evidence(
                    &serde_json::from_value(args["config"].clone())?,
                    serde_json::from_value(args["review"].clone())?,
                ));
            }
            return Ok(serde_json::to_value(inspection)?);
        }
        "workflow_draft" => lab.save_draft(
            args["name"].as_str().unwrap_or("").into(),
            serde_json::from_value(args["config"].clone())?,
            serde_json::from_value(args["review"].clone())?,
        )?,
        "workflow_record" => {
            return Ok(serde_json::to_value(lab.record_verification(
                serde_json::from_value(args["config"].clone())?,
                serde_json::from_value(args["review"].clone())?,
                args["kind"].as_str().unwrap_or("").into(),
            )?)?)
        }
        "workflow_simulation_apply" => {
            lab.apply_settings(serde_json::from_value(args["config"].clone())?, true)?
        }
        "pwm_self_test" => lab.pwm_self_test(
            args["authorized"].as_bool().unwrap_or(false),
            args["isolatedAndWired"].as_bool().unwrap_or(false),
        )?,
        "investigation_recover" => {
            lab.recover_investigation(args["authorized"].as_bool().unwrap_or(false))?
        }
        "investigation_snapshot" => return Ok(serde_json::to_value(lab.investigation.view(lab)?)?),
        "investigation_approve" => lab.investigation.approve(
            lab.clone(),
            args["key"].as_str().unwrap_or_default().into(),
            args["authorized"].as_bool().unwrap_or(false),
            args["batteryDisconnected"].as_bool().unwrap_or(false),
            String::new(),
            false,
        )?,
        "audio_snapshot" => {
            return Ok(serde_json::to_value(
                lab.acoustics.view(&lab.view()?.device)?,
            )?)
        }
        "audio_devices" => return Ok(json!([])),
        "audio_action" => {
            let action: lab_host::acoustics::Action =
                serde_json::from_value(args["action"].clone())?;
            if matches!(
                &action,
                lab_host::acoustics::Action::StopDiagnostics
                    | lab_host::acoustics::Action::Unexpected { .. }
            ) {
                let _ = lab.stop();
            }
            if let lab_host::acoustics::Action::ImportMeasurements { text, source } = &action {
                if lab_host::diagnostics::measurements::csv(text, source)
                    .map_err(anyhow::Error::msg)?
                    .alarm
                {
                    let _ = lab.stop();
                }
            }
            let context = lab.diagnostic_context(
                serde_json::from_value(args["battery"].clone())?,
                args["escModel"].as_str().unwrap_or("WANGCL 40A").into(),
            )?;
            let starting = matches!(&action, lab_host::acoustics::Action::SmartStart { .. });
            if matches!(&action, lab_host::acoustics::Action::PauseAudio)
                && lab.investigation.view(lab)?.busy
            {
                let _ = lab.stop();
            }
            lab.acoustics
                .act(action, context, &lab.view()?.device, false)?;
            if starting {
                lab.investigation.begin(lab.clone())?;
            }
        }
        "transmitter_control" => lab.transmitter_control(
            serde_json::from_value(args["action"].clone())?,
            args["authorized"].as_bool().unwrap_or(false),
        )?,
        "transmitter_save" => lab.transmitter_save(
            args["name"].as_str().unwrap_or("").into(),
            serde_json::from_value(args["config"].clone())?,
        )?,
        "transmitter_load" => {
            return Ok(serde_json::to_value(
                lab.transmitter_load(args["name"].as_str().unwrap_or(""))?,
            )?)
        }
        "snapshot" => return Ok(serde_json::to_value(lab.view()?)?),
        "ports" => return Ok(json!([])),
        "connect" => {
            let target = args["target"].as_str().unwrap_or("");
            if !["simulator", "simulator-mismatch", "simulator-errors"].contains(&target) {
                bail!("UI tests never open physical devices");
            }
            lab.connect(target, false)?;
        }
        "disconnect" => lab.disconnect()?,
        "emergency_stop" => lab.stop()?,
        "workflow_navigate" => {
            lab.navigate(serde_json::from_value::<Step>(args["step"].clone())?)?
        }
        "workflow_edit" => lab.invalidate_review(),
        "workflow_apply" => {
            lab.apply_review_settings(serde_json::from_value(args["config"].clone())?)?
        }
        "workflow_save" => lab.save_review(
            args["name"].as_str().unwrap_or("").into(),
            serde_json::from_value(args["config"].clone())?,
            serde_json::from_value::<Review>(args["review"].clone())?,
        )?,
        "workflow_control" => lab.control(
            serde_json::from_value::<Control>(args["action"].clone())?,
            args["authorized"].as_bool().unwrap_or(false),
        )?,
        "export_logs" => {
            return Ok(json!(
                lab.export_logs(args["csv"].as_bool().unwrap_or(false))?
            ))
        }
        "doctor" => return Ok(json!([])),
        _ => bail!("Test adapter does not support {cmd}"),
    };
    Ok(Value::Null)
}
fn serve(mut stream: TcpStream, lab: &Arc<Mutex<Laboratory>>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut data = vec![];
    let mut buffer = [0u8; 4096];
    let mut expected = None;
    loop {
        let n = stream.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..n]);
        if data.len() > 65536 {
            bail!("request too large");
        }
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&data[..end]);
            let length = header
                .lines()
                .find_map(|l| {
                    l.to_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|n| n.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            expected = Some(end + 4 + length);
            if data.len() >= expected.unwrap() {
                break;
            }
        }
    }
    let end = data
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(data.len());
    let header = String::from_utf8_lossy(&data[..end]);
    let result = if header.starts_with("POST ") {
        let body = &data[(end + 4).min(data.len())..expected.unwrap_or(data.len()).min(data.len())];
        match serde_json::from_slice::<Value>(body) {
            Ok(value) => dispatch(
                &mut lab.lock().unwrap(),
                value["command"].as_str().unwrap_or(""),
                value["args"].clone(),
            ),
            Err(e) => Err(e.into()),
        }
    } else {
        Ok(json!("simulator-only UI test server"))
    };
    let body = serde_json::to_string(&match result {
        Ok(value) => json!({"ok":true,"value":value}),
        Err(e) => json!({"ok":false,"error":e.to_string()}),
    })?;
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: http://127.0.0.1:1430\r\nAccess-Control-Allow-Methods: POST, GET, OPTIONS\r\nAccess-Control-Allow-Headers: content-type\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",body.len(),body)?;
    Ok(())
}
fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--simulator-ui-test") {
        bail!("Explicit --simulator-ui-test required");
    }
    let root = std::env::temp_dir().join(format!("nathan-ui-{}", std::process::id()));
    let lab = Arc::new(Mutex::new(Laboratory::new(root)?));
    let listener = TcpListener::bind("127.0.0.1:1431")?;
    for stream in listener.incoming() {
        let lab = lab.clone();
        std::thread::spawn(move || {
            if let Ok(stream) = stream {
                let _ = serve(stream, &lab);
            }
        });
    }
    Ok(())
}
