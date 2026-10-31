//! 开机启动项：枚举注册表 Run 键 + 启动文件夹；
//! 启停用采用任务管理器同款机制（写 HKCU StartupApproved 标志，无需管理员）。

use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupItem {
    pub id: String,
    pub name: String,
    pub command: String,
    /// HKCU / HKLM / folder
    pub source: String,
    pub enabled: bool,
    pub can_toggle: bool,
}

const RUN_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub fn get_startup_items() -> Vec<StartupItem> {
    let mut items = Vec::new();
    #[cfg(windows)]
    win_impl::list(&mut items);
    #[cfg(windows)]
    win_impl::list_folder_items(&mut items);
    items
}

pub fn set_enabled(source: &str, name: &str, enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    return win_impl::set_enabled(source, name, enabled);
    #[cfg(not(windows))]
    {
        let _ = (source, name, enabled);
        Err("仅支持 Windows".into())
    }
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_BINARY,
    };
    use winreg::{RegKey, RegValue};

    fn startup_approved_flag(bytes: &[u8]) -> bool {
        // StartupApproved 二进制：首字节奇数 = 禁用（0x03），偶数 = 启用（0x02）
        bytes.first().map(|f| f % 2 == 1).unwrap_or(false)
    }

    /// 读取 HKCU 的 StartupApproved 中某项是否被禁用；没有记录视为启用
    /// （HKLM 项的任务管理器禁用状态同样写在 HKCU 的 StartupApproved，故不看来源）
    fn is_disabled(name: &str) -> bool {
        let hk = match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(APPROVED_PATH, KEY_READ) {
            Ok(k) => k,
            Err(_) => return false,
        };
        // HKLM 项在 TM 中也是写到 HKCU 的 StartupApproved（用户级覆盖）
        match hk.get_raw_value(name) {
            Ok(v) => startup_approved_flag(&v.bytes),
            Err(_) => false,
        }
    }

    pub fn list(out: &mut Vec<StartupItem>) {
        for (source, hive) in [("HKCU", HKEY_CURRENT_USER), ("HKLM", HKEY_LOCAL_MACHINE)] {
            let hk = match RegKey::predef(hive).open_subkey_with_flags(RUN_PATH, KEY_READ) {
                Ok(k) => k,
                Err(_) => continue,
            };
            let names: Vec<String> = hk
                .enum_values()
                .filter_map(|r| r.ok())
                .map(|(n, _)| n)
                .collect();
            for name in names {
                let command: String = hk.get_value(&name).unwrap_or_default();
                let enabled = !is_disabled(&name);
                out.push(StartupItem {
                    id: format!("{source}:{name}"),
                    name,
                    command,
                    source: source.into(),
                    enabled,
                    can_toggle: true,
                });
            }
        }
    }

    pub fn list_folder_items(out: &mut Vec<StartupItem>) {
        for (label, base) in [
            ("用户", std::env::var("APPDATA").ok()),
            ("公共", std::env::var("PROGRAMDATA").ok()),
        ] {
            let Some(base) = base else { continue };
            let dir = std::path::Path::new(&base)
                .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for entry in rd.filter_map(|e| e.ok()) {
                let path = entry.path();
                let name = match path.file_name().and_then(|n| n.to_str()) {
                    Some(n) if n != "desktop.ini" => n.to_string(),
                    _ => continue,
                };
                out.push(StartupItem {
                    id: format!("folder:{}", path.to_string_lossy()),
                    name,
                    command: path.to_string_lossy().into_owned(),
                    source: format!("folder:{label}"),
                    enabled: true,
                    can_toggle: false,
                });
            }
        }
    }

    pub fn set_enabled(source: &str, name: &str, enabled: bool) -> Result<(), String> {
        // 确认 Run 值存在（HKLM 项读取不需要管理员）
        let run_hive = match source {
            "HKLM" => HKEY_LOCAL_MACHINE,
            _ => HKEY_CURRENT_USER,
        };
        let run_key = RegKey::predef(run_hive)
            .open_subkey_with_flags(RUN_PATH, KEY_READ)
            .map_err(|e| format!("打开注册表失败：{e}"))?;
        if run_key.get_value::<String, _>(name).is_err() {
            return Err(format!("启动项 {name} 不存在"));
        }

        // 写 HKCU StartupApproved 覆盖标志（对 HKLM 项同样生效，无需管理员）
        let approved = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(APPROVED_PATH, KEY_SET_VALUE)
            .or_else(|_| {
                RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey(APPROVED_PATH)
                    .map(|(k, _)| k)
            })
            .map_err(|e| format!("打开 StartupApproved 失败：{e}"))?;

        let mut data = vec![0u8; 12];
        data[0] = if enabled { 0x02 } else { 0x03 };
        approved
            .set_raw_value(name, &RegValue { vtype: REG_BINARY, bytes: data })
            .map_err(|e| format!("写入状态失败：{e}"))?;
        Ok(())
    }
}
