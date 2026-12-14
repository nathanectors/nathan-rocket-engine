use lab_host::{
    device::Port,
    experiments::Experiment,
    laboratory::{JobRequest, Laboratory, View},
    store::Profile,
    tooling::Health,
};
use tauri::{Manager, State};
fn simulation_only() -> bool {
    std::env::var("NATHAN_DEV_SIMULATION").as_deref() == Ok("1")
}
#[tauri::command]
async fn transmitter_control(
    lab: State<'_, Laboratory>,
    action: lab_host::transmitter::Control,
    authorized: bool,
) -> Result<(), String> {
    lab.transmitter_control(action, authorized)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn transmitter_save(
    lab: State<'_, Laboratory>,
    name: String,
    config: esc_core::config::Config,
) -> Result<(), String> {
    lab.transmitter_save(name, config)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn transmitter_load(
    lab: State<'_, Laboratory>,
    name: String,
) -> Result<esc_core::config::Config, String> {
    lab.transmitter_load(&name).map_err(|e| e.to_string())
}
#[tauri::command]
async fn snapshot(lab: State<'_, Laboratory>) -> Result<View, String> {
    lab.view().map_err(|e| e.to_string())
}
#[tauri::command]
async fn ports() -> Result<Vec<Port>, String> {
    if simulation_only() {
        return Ok(vec![]);
    }
    lab_host::device::ports().map_err(|e| e.to_string())
}
#[tauri::command]
async fn doctor() -> Vec<Health> {
    lab_host::tooling::doctor()
}
#[tauri::command]
async fn connect(
    lab: State<'_, Laboratory>,
    target: String,
    authorized: bool,
) -> Result<(), String> {
    if simulation_only() && !target.starts_with("simulator") {
        return Err("Hardware access is disabled in this development session".into());
    }
    lab.connect(&target, authorized).map_err(|e| e.to_string())
}
#[tauri::command]
async fn disconnect(lab: State<'_, Laboratory>) -> Result<(), String> {
    lab.disconnect().map_err(|e| e.to_string())
}
#[tauri::command]
async fn emergency_stop(lab: State<'_, Laboratory>) -> Result<(), String> {
    lab.stop().map_err(|e| e.to_string())
}
#[tauri::command]
async fn operation(
    lab: State<'_, Laboratory>,
    command: esc_protocol::Operation,
    authorized: bool,
) -> Result<(), String> {
    lab.connected()
        .and_then(|c| c.operation(command, authorized))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn console(lab: State<'_, Laboratory>, line: String, authorized: bool) -> Result<(), String> {
    if line.len() > 96 {
        return Err("Console line exceeds 96 bytes".into());
    }
    let cmd = esc_protocol::Command::parse(&line).map_err(str::to_owned)?;
    lab.connected()
        .and_then(|c| c.operation(esc_protocol::Operation::Esc(cmd), authorized))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn heartbeat(lab: State<'_, Laboratory>, enabled: bool) -> Result<(), String> {
    lab.connected()
        .and_then(|c| c.heartbeat(enabled))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn firmware_job(lab: State<'_, Laboratory>, request: JobRequest) -> Result<(), String> {
    if simulation_only()
        && !matches!(
            request.action,
            lab_host::laboratory::JobAction::Build | lab_host::laboratory::JobAction::Clean
        )
    {
        return Err("Flashing and reset are disabled in simulation-only development".into());
    }
    lab.start_job(request).map_err(|e| e.to_string())
}
#[tauri::command]
async fn cancel_job(lab: State<'_, Laboratory>) -> Result<(), String> {
    lab.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}
#[tauri::command]
async fn choose_image() -> Result<Option<String>, String> {
    let path = rfd::AsyncFileDialog::new()
        .set_title("Select compatible original ESP32 ELF")
        .pick_file()
        .await;
    path.map(|p| Laboratory::choose_image(p.path()))
        .transpose()
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn save_profile(lab: State<'_, Laboratory>, profile: Profile) -> Result<(), String> {
    lab.store
        .save_profile(profile)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn save_experiment(lab: State<'_, Laboratory>, experiment: Experiment) -> Result<(), String> {
    lab.store
        .save_experiment(&experiment)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn validate_experiment(experiment: Experiment) -> Result<(), String> {
    experiment.validate().map_err(|e| e.to_string())
}
#[tauri::command]
async fn start_experiment(
    lab: State<'_, Laboratory>,
    experiment: Experiment,
    authorized: bool,
) -> Result<(), String> {
    lab.connected()
        .and_then(|c| c.start(experiment, authorized))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn resume_experiment(
    lab: State<'_, Laboratory>,
    actual: String,
    beeps: String,
    authorized: bool,
) -> Result<(), String> {
    lab.connected()
        .and_then(|c| c.resume(actual, beeps, authorized))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn experiment_outcome(lab: State<'_, Laboratory>, outcome: String) -> Result<(), String> {
    lab.connected()
        .and_then(|c| c.outcome(outcome))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn export_logs(lab: State<'_, Laboratory>, csv: bool) -> Result<String, String> {
    lab.export_logs(csv).map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_edit(lab: State<'_, Laboratory>) -> Result<(), String> {
    lab.invalidate_review();
    Ok(())
}
#[tauri::command]
async fn workflow_navigate(
    lab: State<'_, Laboratory>,
    step: lab_host::workflow::Step,
) -> Result<(), String> {
    lab.navigate(step).map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_apply(
    lab: State<'_, Laboratory>,
    config: esc_core::config::Config,
) -> Result<(), String> {
    lab.apply_review_settings(config).map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_save(
    lab: State<'_, Laboratory>,
    name: String,
    config: esc_core::config::Config,
    review: lab_host::workflow::Review,
) -> Result<(), String> {
    lab.save_review(name, config, review)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_select(lab: State<'_, Laboratory>, name: String) -> Result<Profile, String> {
    lab.select_profile(&name).map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_inspect(
    lab: State<'_, Laboratory>,
    config: esc_core::config::Config,
    simulation_extended: bool,
    review: Option<lab_host::workflow::Review>,
) -> Result<lab_host::workflow::Inspection, String> {
    let mut inspection = lab
        .inspect_settings(config.clone(), simulation_extended)
        .map_err(|e| e.to_string())?;
    inspection.review = review.map(|r| lab.review_evidence(&config, r));
    Ok(inspection)
}
#[tauri::command]
async fn workflow_draft(
    lab: State<'_, Laboratory>,
    name: String,
    config: esc_core::config::Config,
    review: lab_host::workflow::Review,
) -> Result<(), String> {
    lab.save_draft(name, config, review)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_record(
    lab: State<'_, Laboratory>,
    config: esc_core::config::Config,
    review: lab_host::workflow::Review,
    kind: String,
) -> Result<lab_host::workflow::Review, String> {
    lab.record_verification(config, review, kind)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_simulation_apply(
    lab: State<'_, Laboratory>,
    config: esc_core::config::Config,
) -> Result<(), String> {
    lab.apply_settings(config, true).map_err(|e| e.to_string())
}
#[tauri::command]
async fn workflow_control(
    lab: State<'_, Laboratory>,
    action: lab_host::workflow::Control,
    authorized: bool,
) -> Result<(), String> {
    lab.control(action, authorized).map_err(|e| e.to_string())
}
#[tauri::command]
async fn audio_snapshot(
    lab: State<'_, Laboratory>,
) -> Result<lab_host::acoustics::AudioView, String> {
    lab.acoustics
        .view(&lab.view().map_err(|e| e.to_string())?.device)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn audio_devices() -> Result<Vec<lab_host::acoustics::Microphone>, String> {
    lab_host::acoustics::Acoustics::microphones().map_err(|e| e.to_string())
}
#[tauri::command]
async fn audio_action(
    lab: State<'_, Laboratory>,
    action: lab_host::acoustics::Action,
    battery: Option<lab_host::diagnostics::Battery>,
    esc_model: String,
) -> Result<(), String> {
    if matches!(
        action,
        lab_host::acoustics::Action::StopDiagnostics
            | lab_host::acoustics::Action::Unexpected { .. }
    ) {
        let _ = lab.stop();
    }
    if let lab_host::acoustics::Action::ImportMeasurements { text, source } = &action {
        let imported =
            lab_host::diagnostics::measurements::csv(text, source).map_err(|e| e.to_string())?;
        if imported.alarm {
            let _ = lab.stop();
        }
    }
    let starting = matches!(&action, lab_host::acoustics::Action::SmartStart { .. });
    if matches!(&action, lab_host::acoustics::Action::PauseAudio) && lab.investigation.is_busy() {
        let _ = lab.stop();
    }
    let context = lab
        .diagnostic_context(battery, esc_model)
        .map_err(|e| e.to_string())?;
    let snapshot = lab.view().map_err(|e| e.to_string())?.device;
    lab.acoustics
        .act(action, context, &snapshot, true)
        .map_err(|e| e.to_string())?;
    if starting {
        lab.investigation
            .begin(lab.inner().clone())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[tauri::command]
async fn investigation_recover(lab: State<'_, Laboratory>, authorized: bool) -> Result<(), String> {
    lab.recover_investigation(authorized)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn investigation_snapshot(
    lab: State<'_, Laboratory>,
) -> Result<lab_host::coordinator::View, String> {
    lab.investigation
        .view(lab.inner())
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn investigation_approve(
    lab: State<'_, Laboratory>,
    key: String,
    authorized: bool,
    battery_disconnected: bool,
    microphone: String,
) -> Result<(), String> {
    lab.investigation
        .approve(
            lab.inner().clone(),
            key,
            authorized,
            battery_disconnected,
            microphone,
            true,
        )
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn audio_import_reference(lab: State<'_, Laboratory>) -> Result<Option<String>, String> {
    if lab
        .investigation
        .view(lab.inner())
        .map_err(|e| e.to_string())?
        .busy
    {
        return Err("Wait for the investigation to finish before importing a reference".into());
    }
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Import local reference audio; not ESC evidence")
        .add_filter("WAV recording", &["wav"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    if std::fs::metadata(file.path())
        .map_err(|e| e.to_string())?
        .len()
        > 50_000_000
    {
        return Err("WAV must be at most 50 MB / 60 seconds".into());
    }
    let bytes = std::fs::read(file.path()).map_err(|e| e.to_string())?;
    let source = file
        .path()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let context = lab
        .diagnostic_context(None, "WANGCL 40A".into())
        .map_err(|e| e.to_string())?;
    lab.acoustics
        .import_reference(&bytes, source, context)
        .map(Some)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn gy91_listen(
    lab: State<'_, Laboratory>,
    enabled: bool,
    battery_disconnected: bool,
) -> Result<(), String> {
    lab.gy91_listen(enabled, battery_disconnected)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn gy91_probe(lab: State<'_, Laboratory>, battery_disconnected: bool) -> Result<(), String> {
    lab.gy91_probe(battery_disconnected)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn pwm_self_test(
    lab: State<'_, Laboratory>,
    authorized: bool,
    isolated_and_wired: bool,
) -> Result<(), String> {
    lab.pwm_self_test(authorized, isolated_and_wired)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn diagnostic_startup(
    lab: State<'_, Laboratory>,
    authorized: bool,
    battery_disconnected: bool,
) -> Result<(), String> {
    lab.diagnostic_startup(authorized, battery_disconnected)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn measurement_import(lab: State<'_, Laboratory>) -> Result<Option<String>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Import independent instrument CSV")
        .add_filter("Instrument capture", &["csv"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let metadata = std::fs::metadata(file.path()).map_err(|e| e.to_string())?;
    if metadata.len() > 5_000_000 {
        return Err("Capture must be at most 5 MB".into());
    }
    let text = std::fs::read_to_string(file.path()).map_err(|e| e.to_string())?;
    let source = file
        .path()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let imported = lab_host::diagnostics::measurements::csv(&text, &source)?;
    if imported.alarm {
        let _ = lab.stop();
    }
    let context = lab
        .diagnostic_context(None, "WANGCL 40A".into())
        .map_err(|e| e.to_string())?;
    let snapshot = lab.view().map_err(|e| e.to_string())?.device;
    lab.acoustics
        .act(
            lab_host::acoustics::Action::ImportMeasurements {
                text,
                source: source.clone(),
            },
            context,
            &snapshot,
            true,
        )
        .map_err(|e| e.to_string())?;
    Ok(Some(source))
}
#[tauri::command]
async fn audio_export(
    lab: State<'_, Laboratory>,
    ids: Vec<String>,
) -> Result<Option<String>, String> {
    let Some(parent) = rfd::AsyncFileDialog::new()
        .set_title("Choose a folder for the local WAV + JSON diagnostic bundle")
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    lab.acoustics
        .export(parent.path().to_path_buf(), ids)
        .map(|p| Some(p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let directory = if simulation_only() {
                std::env::temp_dir().join(format!("nathan-dev-simulation-{}", std::process::id()))
            } else {
                app.path().app_data_dir()?
            };
            let lab = Laboratory::new(directory)?;
            let startup = lab.clone();
            app.manage(lab);
            std::thread::spawn(move || {
                if simulation_only() {
                    let _ = startup.connect("simulator", false);
                } else {
                    let _ = startup.restore_startup(true);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            transmitter_control,
            transmitter_save,
            transmitter_load,
            diagnostic_startup,
            pwm_self_test,
            gy91_probe,
            gy91_listen,
            investigation_snapshot,
            investigation_recover,
            investigation_approve,
            audio_import_reference,
            audio_snapshot,
            audio_devices,
            audio_action,
            audio_export,
            measurement_import,
            workflow_select,
            workflow_inspect,
            workflow_draft,
            workflow_record,
            workflow_simulation_apply,
            workflow_edit,
            workflow_navigate,
            workflow_apply,
            workflow_save,
            workflow_control,
            snapshot,
            ports,
            doctor,
            connect,
            disconnect,
            emergency_stop,
            operation,
            console,
            heartbeat,
            firmware_job,
            cancel_job,
            choose_image,
            save_profile,
            save_experiment,
            validate_experiment,
            start_experiment,
            resume_experiment,
            experiment_outcome,
            export_logs
        ])
        .build(tauri::generate_context!())
        .expect("Tauri initialization")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { .. } = event {
                let lab = app.state::<Laboratory>();
                lab.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                lab.acoustics.stop_all();
                let _ = lab.stop();
                let _ = lab.disconnect();
            }
        });
}
