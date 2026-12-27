//! 应用内更新检查与安装。
//! 更新源 URL 在设置页可配(运行时覆盖 tauri.conf.json 的默认端点),
//! 签名密钥见 backend/keys/(私钥不入库)。

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

use crate::AppState;

type Url = url::Url;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMeta {
    pub version: String,
    pub notes: String,
    pub current_version: String,
}

/// 检查更新:有新版本时把 Update 对象暂存到 AppState 供安装使用
#[tauri::command]
pub async fn check_updates(
    app: AppHandle,
    endpoint: String,
) -> Result<Option<UpdateMeta>, String> {
    let raw = endpoint.trim();
    let mut urls: Vec<Url> = Vec::new();
    if raw.is_empty() || raw == crate::config::DEFAULT_UPDATE_ENDPOINT {
        urls.push(
            crate::config::DEFAULT_UPDATE_ENDPOINT
                .parse::<Url>()
                .map_err(|e| format!("默认更新源无效:{e}"))?,
        );
        urls.push(
            crate::config::FALLBACK_UPDATE_ENDPOINT
                .parse::<Url>()
                .map_err(|e| format!("备用更新源无效:{e}"))?,
        );
    } else {
        urls.push(raw.parse::<Url>().map_err(|e| format!("更新源地址无效:{e}"))?);
    }
    let updater = app
        .updater_builder()
        .endpoints(urls)
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| format!("检查更新失败:{e}"))?;

    let meta = update.map(|u| {
        let meta = UpdateMeta {
            version: u.version.clone(),
            notes: u.body.clone().unwrap_or_default(),
            current_version: u.current_version.clone(),
        };
        let state = app.state::<AppState>();
        *state
            .pending_update
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(u);
        meta
    });
    Ok(meta)
}

/// 下载并安装已检查到的更新(带进度事件 update-progress),完成后自动重启
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let update = {
        let state = app.state::<AppState>();
        state
            .pending_update
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .ok_or_else(|| "请先检查更新".to_string())?
    };
    let app2 = app.clone();
    update
        .download_and_install(
            |chunk, total| {
                use tauri::Emitter;
                let _ = app2.emit(
                    "update-progress",
                    serde_json::json!({ "downloaded": chunk, "total": total }),
                );
            },
            || {},
        )
        .await
        .map_err(|e| format!("下载或安装更新失败:{e}"))?;
    app.restart();
}

#[tauri::command]
pub fn install_update_available(app: AppHandle) -> bool {
    let state = app.state::<AppState>();
    state
        .pending_update
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_some()
}
