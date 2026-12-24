#[tauri::command]
fn get_runtime_info() -> serde_json::Value {
    serde_json::json!({
        "app": "MusicFree",
        "shell": "Tauri 2 + Rust",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_runtime_info])
        .run(tauri::generate_context!())
        .expect("error while running MusicFree desktop");
}
