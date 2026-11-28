use lab_host::{
    device::Port,
    experiments::Experiment,
    laboratory::{JobRequest, Laboratory, View},
    store::Profile,
    tooling::Health,
};
use tauri::{Manager, State};
#[tauri::command]
async fn snapshot(lab: State<'_, Laboratory>) -> Result<View, String> {
    lab.view().map_err(|e| e.to_string())
}
#[tauri::command]
async fn ports() -> Result<Vec<Port>, String> {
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
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            app.manage(Laboratory::new(directory)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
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
                let _ = lab.stop();
                let _ = lab.disconnect();
            }
        });
}
