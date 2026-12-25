// =============================================================================
// MusicFree Tauri 2 桌面端外壳入口
// 职责：只负责原生桌面系统能力（窗口控制、未来扩展系统托盘/全局快捷键/Mica 毛玻璃），
// 所有音乐检索、数据库与 AI 业务逻辑均完全解耦在独立的 `apps/server` 后端服务中。
// =============================================================================

/// 暴露给前端调用的示例 Tauri Command（演示前后端 IPC 通信方式）
#[tauri::command]
fn get_runtime_info() -> serde_json::Value {
    serde_json::json!({
        "app": "MusicFree",
        "shell": "Tauri 2 + Rust",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH
    })
}

/// 启动 Tauri 2 桌面应用并注册命令处理器
#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[allow(clippy::expect_used)] // 桌面主循环启动失败属于不可恢复错误
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_runtime_info])
        .run(tauri::generate_context!())
        .expect("error while running MusicFree desktop");
}
