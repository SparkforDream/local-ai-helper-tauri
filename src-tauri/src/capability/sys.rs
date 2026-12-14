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
            desc: "打开 Windows 自带的常用查看界面（仅限任务管理器、存储空间、网络设置、系统更新、已安装应用、设备加密设置）",
            when: "用户希望直接打开任务管理器、磁盘清理/存储设置、网络设置、系统更新、应用卸载或设备加密页时使用",
            params: vec![Param {
                name: "target",
                desc: "只能取白名单值之一：taskmgr / storage / network / update / apps / bitlocker",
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
        Capability {
            id: "sys.bloat_audit",
            desc: "只读审计已安装软件与根目录活跃计划任务，识别 2345 全家桶、假解压/假PDF、弹窗驱动助手等常见广告与弹窗源头",
            when: "用户问「电脑老弹广告」「谁在后台弹窗」「有没有流氓软件或全家桶」时使用",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：scannedApps / scannedTasks / suspectCount / suspectApps / suspectTasks / summary / guidance",
        },
        Capability {
            id: "sys.bitlocker_check",
            desc: "免管理员只读检查各硬盘分区（重点 C 盘）是否开启了 Windows BitLocker / 设备加密，提前预警防止更新 BIOS 锁盘丢资料",
            when: "用户问「我电脑有没有开 BitLocker」「会不会自动加密锁盘」「怎么查设备加密」时使用",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：drives / cDriveState / riskWarning / summary / guidance",
        },
    ]
}

pub fn resolve_target(target: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    match target.trim().to_ascii_lowercase().as_str() {
        "taskmgr" => Some(("任务管理器", "taskmgr.exe", &[])),
        "storage" => Some(("存储空间设置", "explorer.exe", &["ms-settings:storagesense"])),
        "network" => Some(("网络设置", "explorer.exe", &["ms-settings:network"])),
        "update" => Some(("Windows 更新", "explorer.exe", &["ms-settings:windowsupdate"])),
        "apps" => Some(("已安装的应用", "explorer.exe", &["ms-settings:appsfeatures"])),
        "bitlocker" => Some(("设备加密设置", "explorer.exe", &["ms-settings:deviceencryption"])),
        _ => None,
    }
}

pub fn open(args: &Args) -> Result<Value, String> {
    let raw = args.str("target").ok_or("缺少 target")?;
    let (label, exe, extra) = resolve_target(raw).ok_or_else(|| {
        format!("不支持打开该项：{raw}（仅允许 taskmgr / storage / network / update / apps / bitlocker）")
    })?;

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

/// 纯函数：识别常见国内高频弹窗/捆绑全家桶软件（宁缺毋滥，不误伤常规软件）。
pub fn classify_bloat_app(name: &str, publisher: &str) -> Option<(&'static str, &'static str)> {
    let lower = format!("{} {}", name, publisher).to_ascii_lowercase();
    let rules: &[(&[&str], &str, &str)] = &[
        (
            &["2345", "haozip", "好压", "看图王", "王牌输入法"],
            "high",
            "2345 系高发弹窗/改主页全家桶，建议在「已安装的应用」中卸载并用火绒清残留",
        ),
        (
            &["快压", "kuaizip", "万能压缩", "布丁压缩", "360压缩", "好压"],
            "high",
            "易夹带弹窗的压缩软件，建议卸载后换开源免费的 7-Zip",
        ),
        (
            &["驱动精灵", "驱动人生", "360驱动大师", "鲁大师", "ludashi"],
            "high",
            "高频弹窗/诱导装全家桶工具，平时无需常驻，装完驱动建议直接卸载",
        ),
        (
            &["360安全卫士", "360杀毒", "360安全浏览器", "360极速浏览器", "360软件管家"],
            "high",
            "常伴随新闻弹窗与捆绑升级，如不依赖可换用系统自带 Defender 或火绒安全",
        ),
        (
            &["金山毒霸", "毒霸", "猎豹清理", "猎豹护眼", "猎豹浏览器"],
            "high",
            "常见广告弹窗来源，建议在应用列表中卸载",
        ),
        (
            &["极速pdf", "风云pdf", "金舟pdf", "闪电pdf", "福昕弹窗", "嗨格式pdf"],
            "high",
            "常见抢占 PDF 图标并弹窗的阅读器，日常看 PDF 直接用 Edge/Chrome 即可",
        ),
        (
            &["快玩游戏盒", "4399游戏盒", "小鸟壁纸", "元气壁纸", "飞火动态壁纸", "热点资讯", "天气王"],
            "high",
            "桌面常驻推广/弹窗类工具，不用建议直接卸载",
        ),
    ];

    for (keys, level, reason) in rules {
        if keys.iter().any(|k| lower.contains(k)) {
            return Some((level, reason));
        }
    }
    None
}

/// 纯函数：识别可疑根目录计划任务（排除微软/主流硬件厂商任务）。
pub fn classify_bloat_task(name: &str, action: &str) -> Option<&'static str> {
    let lower = format!("{} {}", name, action).to_ascii_lowercase();
    let trusted = [
        "microsoft",
        "windows",
        "edgeupdate",
        "onedrive",
        "googleupdate",
        "nvidia",
        "intel",
        "amd",
        "realtek",
        "huorong",
        "sysdiag",
        "steam",
    ];
    if trusted.iter().any(|k| lower.contains(k)) {
        return None;
    }
    let suspicious = [
        "2345", "360", "ludashi", "mydrivers", "drivergenius", "drivertalent",
        "duba", "liebao", "kuaizip", "haozip", "mini", "popup", "news",
        "adpop", "weather", "wallpaper", "gamebox",
    ];
    if suspicious.iter().any(|k| lower.contains(k)) {
        return Some("疑似第三方定时唤醒/弹窗计划任务，可在任务计划程序（taskschd.msc）中核对后禁用");
    }
    None
}

pub fn evaluate_bloat_audit(raw_apps: &[Value], raw_tasks: &[Value]) -> Value {
    let mut seen_apps = std::collections::HashSet::new();
    let mut suspect_apps: Vec<Value> = Vec::new();
    for app in raw_apps {
        let name = app.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let publisher = app.get("publisher").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() || !seen_apps.insert(name.to_ascii_lowercase()) {
            continue;
        }
        if let Some((level, reason)) = classify_bloat_app(name, publisher) {
            suspect_apps.push(json!({
                "name": name,
                "publisher": publisher,
                "level": level,
                "reason": reason,
            }));
        }
    }

    let mut suspect_tasks: Vec<Value> = Vec::new();
    for task in raw_tasks {
        let name = task.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let action = task.get("action").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        if let Some(reason) = classify_bloat_task(name, action) {
            suspect_tasks.push(json!({
                "name": name,
                "action": action,
                "reason": reason,
            }));
        }
    }

    let suspect_count = suspect_apps.len() + suspect_tasks.len();
    let summary = if suspect_count == 0 {
        format!(
            "共只读审计了 {} 款已安装软件和 {} 条根目录活跃计划任务，未发现常见 2345/假解压/全家桶弹窗源头。",
            raw_apps.len(),
            raw_tasks.len()
        )
    } else {
        format!(
            "共审计 {} 款已装软件与 {} 条活跃计划任务，发现 {} 处常见弹窗/全家桶嫌疑项（只读扫描，未自动卸载）。",
            raw_apps.len(),
            raw_tasks.len(),
            suspect_count
        )
    };

    let guidance = if suspect_count == 0 {
        vec![
            "如果右下角仍偶尔弹新闻，多数是浏览器网页通知或输入法热点，可在浏览器「设置 → 隐私 → 通知」里关掉。",
            "如需长期防弹窗，可安装免费无广告的火绒安全并开启「弹窗拦截」。",
        ]
    } else {
        vec![
            "打开 Windows「设置 → 应用 → 已安装的应用」，按清单逐个卸载不需要的捆绑软件。",
            "若卸载后仍反复弹广告，按 Win + R 输入 taskschd.msc 核对并禁用可疑定时任务，或装火绒安全开启弹窗拦截。",
        ]
    };

    json!({
        "scannedApps": raw_apps.len(),
        "scannedTasks": raw_tasks.len(),
        "suspectCount": suspect_count,
        "suspectApps": suspect_apps,
        "suspectTasks": suspect_tasks,
        "clean": suspect_count == 0,
        "summary": summary,
        "guidance": guidance,
    })
}

pub fn bloat_audit(_: &Args) -> Result<Value, String> {
    let ps = "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); \
        $apps=@(); \
        $paths=@('HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*'); \
        foreach($p in $paths){ try { Get-ItemProperty $p -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName } | ForEach-Object { $apps += @{name=[string]$_.DisplayName;publisher=[string]$_.Publisher} } } catch {} }; \
        $tasks=@(); \
        try { Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { $_.TaskPath -eq '\\' -and $_.State -ne 'Disabled' } | ForEach-Object { $act=''; if($_.Actions -and $_.Actions.Count -gt 0){ $act=[string]$_.Actions[0].Execute }; $tasks += @{name=[string]$_.TaskName;action=$act} } } catch {}; \
        @{apps=$apps;tasks=$tasks} | ConvertTo-Json -Depth 4 -Compress";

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
                        .map_err(|e| format!("已装软件与计划任务解析失败：{e}"))?;
                    let raw_apps = match parsed.get("apps") {
                        Some(Value::Array(arr)) => arr.clone(),
                        Some(v) if v.is_object() => vec![v.clone()],
                        _ => vec![],
                    };
                    let raw_tasks = match parsed.get("tasks") {
                        Some(Value::Array(arr)) => arr.clone(),
                        Some(v) if v.is_object() => vec![v.clone()],
                        _ => vec![],
                    };
                    return Ok(evaluate_bloat_audit(&raw_apps, &raw_tasks));
                }
            }
        }
    }
    Err("无法读取已安装软件与计划任务清单".into())
}

/// 纯函数：解析 Shell.Application 的 System.Volume.BitLockerProtection 状态值。
/// 官方枚举：1=已开启保护，2=未加密，3=正在加密，4=正在解密，5=已加密但暂停，6=已加密/受保护。
pub fn evaluate_bitlocker_status(raw_drives: &[Value]) -> Value {
    let mut drives: Vec<Value> = Vec::new();
    let mut c_state = "unknown";
    let mut any_encrypted = false;

    for d in raw_drives {
        let letter = d.get("letter").and_then(|v| v.as_str()).unwrap_or("").trim();
        if letter.is_empty() {
            continue;
        }
        let code = d.get("protection").and_then(|v| v.as_i64());
        let (state, label, encrypted) = match code {
            Some(1) => ("on", "已开启 BitLocker 加密保护", true),
            Some(2) => ("off", "未开启加密", false),
            Some(3) => ("encrypting", "正在后台加密中", true),
            Some(4) => ("decrypting", "正在解密中", false),
            Some(5) => ("suspended", "已加密（保护暂停）", true),
            Some(6) => ("on_locked", "已开启设备加密（受保护）", true),
            _ => ("unknown", "未能读取加密状态", false),
        };
        if encrypted {
            any_encrypted = true;
        }
        if letter.eq_ignore_ascii_case("C:") || letter.eq_ignore_ascii_case("C") {
            c_state = state;
        }
        drives.push(json!({
            "letter": letter,
            "code": code,
            "state": state,
            "label": label,
            "encrypted": encrypted,
        }));
    }

    let c_encrypted = matches!(c_state, "on" | "encrypting" | "suspended" | "on_locked");
    let risk_warning = c_encrypted || any_encrypted;

    let summary = if c_encrypted {
        "检测到 C 盘已开启 BitLocker / 设备加密！建议先确认 48 位恢复密钥已备份，或去设置里关闭，避免日后更新 BIOS 锁盘丢资料。".to_string()
    } else if any_encrypted {
        "C 盘未开启加密，但检测到其他分区开启了 BitLocker 加密，建议提前确认恢复密钥已备份。".to_string()
    } else if c_state == "off" {
        "当前 C 盘未开启 BitLocker 设备加密，不用担心更新系统或 BIOS 时突然弹窗索要 48 位恢复密钥。".to_string()
    } else {
        "未能直接读到 BitLocker 加密状态（可能为家庭版精简策略或无权限），可在「设置 → 隐私和安全性 → 设备加密」手动核对。".to_string()
    };

    let guidance = if risk_warning {
        vec![
            "先用手机或浏览器登录微软官方恢复密钥页 https://aka.ms/myrecoverykey 确认能查到 48 位数字密钥并拍照留底。",
            "个人家用电脑如无防盗加密需求，可打开「设置 → 隐私和安全性 → 设备加密」将其关闭（后台自动解密，期间勿断电）。",
        ]
    } else {
        vec![
            "当前无突然锁盘风险；如果以后换新笔记本或重装 Win11，建议拿到手也顺手检查一次设备加密开关。",
        ]
    };

    json!({
        "drives": drives,
        "cDriveState": c_state,
        "riskWarning": risk_warning,
        "summary": summary,
        "guidance": guidance,
    })
}

pub fn bitlocker_check(_: &Args) -> Result<Value, String> {
    let ps = "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); \
        $out=@(); \
        try { \
            $sh=New-Object -ComObject Shell.Application; \
            $disks=Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' -ErrorAction SilentlyContinue; \
            foreach($d in $disks){ \
                $id=[string]$d.DeviceID; \
                $val=$null; \
                try { $val=$sh.NameSpace($id + '\\').Self.ExtendedProperty('System.Volume.BitLockerProtection') } catch {}; \
                $out += @{letter=$id;protection=$val} \
            } \
        } catch {}; \
        @{drives=$out} | ConvertTo-Json -Depth 4 -Compress";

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
                        .map_err(|e| format!("BitLocker 状态解析失败：{e}"))?;
                    let raw_drives = match parsed.get("drives") {
                        Some(Value::Array(arr)) => arr.clone(),
                        Some(v) if v.is_object() => vec![v.clone()],
                        _ => vec![],
                    };
                    return Ok(evaluate_bitlocker_status(&raw_drives));
                }
            }
        }
    }
    Err("无法读取硬盘 BitLocker 设备加密状态".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 白名单只放行六个安全入口() {
        assert!(resolve_target("taskmgr").is_some());
        assert!(resolve_target("storage").is_some());
        assert!(resolve_target("network").is_some());
        assert!(resolve_target("update").is_some());
        assert!(resolve_target("apps").is_some());
        assert!(resolve_target("bitlocker").is_some());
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

    #[test]
    fn 流氓软件与计划任务识别准确不误伤() {
        let apps = vec![
            json!({"name": "7-Zip 24.08 (x64)", "publisher": "Igor Pavlov"}),
            json!({"name": "2345好压", "publisher": "2345.com"}),
            json!({"name": "鲁大师", "publisher": "360"}),
            json!({"name": "Microsoft Edge", "publisher": "Microsoft"}),
        ];
        let tasks = vec![
            json!({"name": "MicrosoftEdgeUpdateTaskMachineCore", "action": "C:\\Program Files\\Microsoft\\EdgeUpdate.exe"}),
            json!({"name": "2345NewsPopup", "action": "C:\\Program Files\\2345\\mini.exe"}),
        ];
        let out = evaluate_bloat_audit(&apps, &tasks);
        assert_eq!(out["suspectCount"], 3);
        assert_eq!(out["suspectApps"].as_array().unwrap().len(), 2);
        assert_eq!(out["suspectTasks"].as_array().unwrap().len(), 1);
        assert_eq!(out["clean"], false);
    }

    #[test]
    fn bitlocker加密状态判别准确() {
        let on_res = evaluate_bitlocker_status(&[
            json!({"letter": "C:", "protection": 1}),
            json!({"letter": "D:", "protection": 2}),
        ]);
        assert_eq!(on_res["cDriveState"], "on");
        assert_eq!(on_res["riskWarning"], true);

        let off_res = evaluate_bitlocker_status(&[
            json!({"letter": "C:", "protection": 2}),
        ]);
        assert_eq!(off_res["cDriveState"], "off");
        assert_eq!(off_res["riskWarning"], false);
    }

    #[test]
    fn 白名单拦截空字符串与路径穿越脏参数() {
        assert!(resolve_target("").is_none());
        assert!(resolve_target("   ").is_none());
        assert!(resolve_target("../cmd").is_none());
        assert!(resolve_target("powershell").is_none());
        assert!(resolve_target("bitlocker;calc").is_none());
        // 大小写规范化放行白名单项，但不放行变体注入
        assert!(resolve_target("APPS").is_some());
        assert!(resolve_target("  bitlocker  ").is_some());
    }

    #[test]
    fn 流氓软件与计划任务空数据降级() {
        let out = evaluate_bloat_audit(&[], &[]);
        assert_eq!(out["suspectCount"], 0);
        assert_eq!(out["clean"], true);
        assert_eq!(out["suspectApps"].as_array().unwrap().len(), 0);
        assert_eq!(out["suspectTasks"].as_array().unwrap().len(), 0);
        assert!(out["summary"].as_str().unwrap().contains("未发现常见"));
    }

    #[test]
    fn 流氓软件与计划任务异常脏字段边界() {
        let apps = vec![
            json!({}),
            json!({"name": "   ", "publisher": "2345.com"}),
            json!({"name": 12345, "publisher": null}),
            json!({"name": "2345好压", "publisher": "2345"}),
            json!({"name": "2345好压", "publisher": "重复大小写去重"}),
            json!({"name": "7-Zip", "publisher": null}),
        ];
        let tasks = vec![
            json!({}),
            json!({"name": "", "action": "C:\\2345\\mini.exe"}),
            json!({"name": "StrangeTask", "action": 999}),
            json!({"name": "2345MiniPop", "action": "C:\\2345\\popup.exe"}),
        ];
        let out = evaluate_bloat_audit(&apps, &tasks);
        assert_eq!(out["suspectApps"].as_array().unwrap().len(), 1);
        assert_eq!(out["suspectTasks"].as_array().unwrap().len(), 1);
        assert_eq!(out["suspectCount"], 2);
    }

    #[test]
    fn bitlocker空数据与未知加密码边界降级() {
        let empty = evaluate_bitlocker_status(&[]);
        assert_eq!(empty["cDriveState"], "unknown");
        assert_eq!(empty["riskWarning"], false);

        let dirty = evaluate_bitlocker_status(&[
            json!({}),
            json!({"letter": "", "protection": 1}),
            json!({"letter": "C:", "protection": "not-a-number"}),
            json!({"letter": "D:", "protection": -99}),
            json!({"letter": "E:", "protection": 999}),
        ]);
        assert_eq!(dirty["cDriveState"], "unknown");
        assert_eq!(dirty["riskWarning"], false);
        assert_eq!(dirty["drives"].as_array().unwrap().len(), 3);
    }
}
