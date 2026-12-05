// ============================================================
// capability/sys.rs —— 受限系统常用面板快捷打开
//
// 只放行固定白名单的只读/查看类系统界面（任务管理器、存储设置、网络设置、系统更新），
// 绝不允许执行任意程序或命令行。
// ============================================================

use super::{Args, Capability, Param, ParamType, Risk};
use serde_json::{json, Value};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn capabilities() -> Vec<Capability> {
    vec![
        Capability {
            id: "sys.open",
            desc: "打开 Windows 自带的常用查看界面（仅限任务管理器、存储空间、网络设置、系统更新）",
            when: "用户希望直接打开任务管理器、磁盘清理/存储设置、网络设置或系统更新页时使用",
            params: vec![Param {
                name: "target",
                desc: "只能取四个白名单值之一：taskmgr（任务管理器）/ storage（存储空间）/ network（网络设置）/ update（系统更新）",
                ty: ParamType::Str { max_len: Some(24) },
                required: true,
                default: None,
            }],
            risk: Risk::Reversible,
            returns: "对象：target / label / opened",
        },
        Capability {
            id: "sys.startup_list",
            desc: "只读列出 Windows 开机自启程序清单，标出常见拖慢开机的第三方软件，不自动修改注册表",
            when: "用户问「开机为什么这么慢」「哪些软件开机自启」「怎么关开机自启」时使用",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：total / heavyCount / items / guidance",
        },
    ]
}

pub fn resolve_target(target: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    match target.trim().to_ascii_lowercase().as_str() {
        "taskmgr" => Some(("任务管理器", "taskmgr.exe", &[])),
        "storage" => Some(("存储空间设置", "explorer.exe", &["ms-settings:storagesense"])),
        "network" => Some(("网络设置", "explorer.exe", &["ms-settings:network"])),
        "update" => Some(("Windows 更新", "explorer.exe", &["ms-settings:windowsupdate"])),
        _ => None,
    }
}

pub fn open(args: &Args) -> Result<Value, String> {
    let raw = args.str("target").ok_or("缺少 target")?;
    let (label, exe, extra) = resolve_target(raw)
        .ok_or_else(|| format!("不支持打开该项：{raw}（仅允许 taskmgr / storage / network / update）"))?;

    let mut cmd = Command::new(exe);
    if !extra.is_empty() {
        cmd.args(extra);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.spawn()
        .map_err(|e| format!("打开{label}失败：{e}"))?;

    Ok(json!({
        "target": raw,
        "label": label,
        "opened": true,
    }))
}

/// 纯函数：给单条开机自启项分类（不改任何系统设置）。
/// 返回 `(category, advice)`，category 取值 `"heavy"` | `"system"` | `"other"`。
pub fn classify_startup_item(name: &str, command: &str) -> (&'static str, &'static str) {
    let hay = format!("{} {}", name, command).to_ascii_lowercase();

    const SYSTEM_KEYS: &[&str] = &[
        "securityhealth",
        "windowsdefender",
        "ctfmon",
        "rtkaud",
        "realtek",
        "igfx",
        "nvbackend",
        "nvcontainer",
        "radeon",
        "amdrsserv",
        "syntp",
        "elan",
        "fxsst",
    ];
    if SYSTEM_KEYS.iter().any(|k| hay.contains(k)) {
        return ("system", "系统或硬件驱动基础项，建议保留，不要禁用");
    }

    const HEAVY_KEYS: &[&str] = &[
        "steam",
        "epicgames",
        "wegame",
        "wechat",
        "weixin",
        "tencent",
        "qqmusic",
        "\\qq.exe",
        "qqprotect",
        "tim.exe",
        "dingtalk",
        "feishu",
        "lark",
        "baidunetdisk",
        "baiduyun",
        "quark",
        "thunder",
        "xunlei",
        "cloudmusic",
        "kugou",
        "kuwo",
        "wps",
        "iqiyi",
        "youku",
        "qqlive",
        "sunlogin",
        "oray",
        "todesk",
        "adobe",
        "creative cloud",
        "wallpaper",
        "msedge",
        "onedrive",
        "uubooster",
        "misterdownloadmanager",
        "lghub",
        "razer",
        "icue",
        "discord",
        "spotify",
    ];
    if HEAVY_KEYS.iter().any(|k| hay.contains(k)) {
        return ("heavy", "常见第三方后台程序，开机通常无需自启，用到再手动打开即可");
    }

    ("other", "第三方程序，如果不认识或平时很少用，可在任务管理器里先禁用观察")
}

/// 纯函数：去重、分类并排序开机自启项（heavy 优先、其次 other、最后 system）。
pub fn evaluate_startup_items(raw_items: &[Value]) -> Value {
    let mut seen = std::collections::HashSet::new();
    let mut enriched: Vec<(u8, Value)> = Vec::new();

    for it in raw_items {
        let name = it.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let command = it.get("command").and_then(|v| v.as_str()).unwrap_or("").trim();
        let location = it.get("location").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() && command.is_empty() {
            continue;
        }
        let key = format!("{}||{}", name.to_ascii_lowercase(), command.to_ascii_lowercase());
        if !seen.insert(key) {
            continue;
        }
        let (category, advice) = classify_startup_item(name, command);
        let rank = match category {
            "heavy" => 0,
            "other" => 1,
            _ => 2,
        };
        enriched.push((
            rank,
            json!({
                "name": name,
                "command": command,
                "location": location,
                "category": category,
                "advice": advice,
            }),
        ));
    }

    enriched.sort_by_key(|(r, _)| *r);
    let items: Vec<Value> = enriched.into_iter().map(|(_, v)| v).collect();
    let heavy_count = items
        .iter()
        .filter(|v| v.get("category").and_then(|c| c.as_str()) == Some("heavy"))
        .count();

    json!({
        "total": items.len(),
        "heavyCount": heavy_count,
        "items": items,
        "guidance": "按 Ctrl + Shift + Esc 打开任务管理器 → 切到「启动应用」→ 右键不需要开机自启的软件选「禁用」（系统基础项保持启用）。",
    })
}

pub fn startup_list(_: &Args) -> Result<Value, String> {
    let ps = "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); \
        $items=@(); \
        try { $w=Get-CimInstance Win32_StartupCommand -ErrorAction SilentlyContinue; \
            foreach($x in $w){ $items += @{name=[string]$x.Name;command=[string]$x.Command;location=[string]$x.Location} } \
        } catch {}; \
        @{items=$items} | ConvertTo-Json -Depth 4 -Compress";

    for exe in ["pwsh.exe", "powershell.exe"] {
        let mut cmd = Command::new(exe);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            ps,
        ]);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        if let Ok(o) = cmd.output() {
            if o.status.success() {
                let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if text.starts_with('{') {
                    let parsed: Value = serde_json::from_str(&text)
                        .map_err(|e| format!("开机自启清单解析失败：{e}"))?;
                    let raw_items = match parsed.get("items") {
                        Some(Value::Array(arr)) => arr.clone(),
                        Some(v) if v.is_object() => vec![v.clone()],
                        _ => vec![],
                    };
                    return Ok(evaluate_startup_items(&raw_items));
                }
            }
        }
    }
    Err("无法读取系统开机自启清单".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 白名单只放行四个安全入口() {
        assert!(resolve_target("taskmgr").is_some());
        assert!(resolve_target("storage").is_some());
        assert!(resolve_target("network").is_some());
        assert!(resolve_target("update").is_some());
        assert!(resolve_target("cmd").is_none());
        assert!(resolve_target("regedit").is_none());
    }

    #[test]
    fn 开机自启分类与排序正确() {
        let raw = vec![
            json!({"name": "SecurityHealth", "command": "%windir%\\system32\\SecurityHealthSystray.exe", "location": "HKLM"}),
            json!({"name": "Steam", "command": "D:\\Steam\\steam.exe -silent", "location": "HKCU"}),
            json!({"name": "Steam", "command": "D:\\Steam\\steam.exe -silent", "location": "HKCU"}),
            json!({"name": "CustomTool", "command": "D:\\tools\\custom.exe", "location": "HKCU"}),
        ];
        let out = evaluate_startup_items(&raw);
        assert_eq!(out["total"], 3);
        assert_eq!(out["heavyCount"], 1);
        assert_eq!(out["items"][0]["name"], "Steam");
        assert_eq!(out["items"][0]["category"], "heavy");
        assert_eq!(out["items"][1]["category"], "other");
        assert_eq!(out["items"][2]["category"], "system");
    }
}
