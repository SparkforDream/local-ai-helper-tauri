// ============================================================
// capability/fs.rs —— 文件系统能力（只读 + 受控空目录建删）
//
// 安全边界（这是本文件最重要的部分）：
//   1. 只读能力带深度与超时限制，跳过系统目录。
//   2. 写/删能力仅允许操作单个空目录：fs.mkdir 只建单层，
//      fs.rmdir_empty 只调 std::fs::remove_dir（非空必拒，绝不递归删）。
//   3. 写/删路径硬锁：必须绝对路径、禁 ..、禁盘符根、禁系统目录。
// ============================================================

use super::{Args, Capability, Param, ParamType, Risk};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 写/删目录授权策略：开启 restrict_to_allowed 后，仅允许在 allowed_dirs 白名单内建/删空目录。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FsPolicy {
    #[serde(default)]
    pub restrict_to_allowed: bool,
    #[serde(default)]
    pub allowed_dirs: Vec<String>,
}

fn policy_path() -> PathBuf {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        if !base.trim().is_empty() {
            return PathBuf::from(base)
                .join("local-ai-helper")
                .join("fs_policy.json");
        }
    }
    PathBuf::from("fs_policy.json")
}

pub fn load_policy() -> FsPolicy {
    let Ok(raw) = fs::read_to_string(policy_path()) else {
        return FsPolicy::default();
    };
    serde_json::from_str::<FsPolicy>(&raw).unwrap_or_default()
}

pub fn save_policy(input: FsPolicy) -> Result<FsPolicy, String> {
    let mut cleaned_dirs = Vec::new();
    for d in input.allowed_dirs {
        let s = d.trim().trim_matches('"').trim_end_matches(['\\', '/']).to_string();
        if s.is_empty() {
            continue;
        }
        let p = PathBuf::from(&s);
        if !p.is_absolute() || s.contains("..") {
            return Err(format!("授权目录必须是合法绝对路径：{s}"));
        }
        if !cleaned_dirs
            .iter()
            .any(|x: &String| x.eq_ignore_ascii_case(&s))
        {
            cleaned_dirs.push(s);
        }
    }
    let cleaned = FsPolicy {
        restrict_to_allowed: input.restrict_to_allowed,
        allowed_dirs: cleaned_dirs,
    };
    let path = policy_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let body = serde_json::to_string_pretty(&cleaned).map_err(|e| format!("序列化失败：{e}"))?;
    fs::write(&path, body).map_err(|e| format!("写入授权策略失败：{e}"))?;
    Ok(cleaned)
}

pub fn pick_folder_dialog() -> Result<Option<String>, String> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = '选择允许助手创建/删除空文件夹的目录'
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $dlg.SelectedPath
}
"#;
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-STA",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("无法打开文件夹选择框：{e}"))?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

fn norm_win_path(s: &str) -> String {
    s.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// 目录边界精确匹配：D:\123 与 D:\123\sub 匹配 D:\123，但 D:\1234 不匹配。
pub fn is_path_within_allowed(target: &Path, allowed_dirs: &[String]) -> bool {
    let t = norm_win_path(&target.to_string_lossy());
    if t.is_empty() {
        return false;
    }
    for dir in allowed_dirs {
        let a = norm_win_path(dir);
        if a.is_empty() {
            continue;
        }
        if t == a || t.starts_with(&format!("{a}\\")) {
            return true;
        }
    }
    false
}

pub fn capabilities() -> Vec<Capability> {
    vec![
        Capability {
            id: "fs.dir_size",
            desc: "算某个目录占多少空间，只算一层子目录",
            when: "用户问「哪个文件夹占地方」「C盘被什么吃掉了」",
            params: vec![Param {
                name: "path",
                desc: "目录路径，如 C:\\\\Users\\\\name\\\\Downloads",
                ty: ParamType::Str { max_len: Some(260) },
                required: true,
                default: None,
            }],
            risk: Risk::ReadOnly,
            returns: "对象：path / totalBytes / entries（每个子项的大小，降序）",
        },
        Capability {
            id: "fs.biggest",
            desc: "在某个目录下找出最大的几个子项",
            when: "用户问「是什么占满了 C 盘」「哪个文件夹最大」",
            params: vec![
                Param {
                    name: "path",
                    desc: "要扫的目录",
                    ty: ParamType::Str { max_len: Some(260) },
                    required: true,
                    default: None,
                },
                Param {
                    name: "n",
                    desc: "返回几个，默认 10",
                    ty: ParamType::Int { min: Some(1), max: Some(50) },
                    required: false,
                    default: Some(json!(10)),
                },
            ],
            risk: Risk::ReadOnly,
            returns: "数组，每项含 name / bytes / isDir，降序",
        },
        Capability {
            id: "fs.exists",
            desc: "检查某个路径是否存在，以及是否是空文件夹",
            when: "需要确认某个文件夹或文件是否存在、是否为空时使用",
            params: vec![Param {
                name: "path",
                desc: "绝对路径，如 D:\\\\123",
                ty: ParamType::Str { max_len: Some(260) },
                required: true,
                default: None,
            }],
            risk: Risk::ReadOnly,
            returns: "对象：path / exists / isDir / isEmpty",
        },
        Capability {
            id: "fs.mkdir",
            desc: "创建一个单层空文件夹（父目录须已存在）",
            when: "用户要求在某位置新建一个文件夹，如在 D 盘根目录建 123",
            params: vec![Param {
                name: "path",
                desc: "要创建的文件夹绝对路径，如 D:\\\\123",
                ty: ParamType::Str { max_len: Some(260) },
                required: true,
                default: None,
            }],
            risk: Risk::Reversible,
            returns: "对象：path / created / alreadyExists",
        },
        Capability {
            id: "fs.rmdir_empty",
            desc: "删除一个空文件夹（如果里面有文件或子文件夹会拒绝删除）",
            when: "用户要求删除一个空文件夹，如删除 D:\\\\123",
            params: vec![Param {
                name: "path",
                desc: "要删除的空文件夹绝对路径，如 D:\\\\123",
                ty: ParamType::Str { max_len: Some(260) },
                required: true,
                default: None,
            }],
            risk: Risk::Dangerous,
            returns: "对象：path / removed",
        },
        Capability {
            id: "fs.c_drive_audit",
            desc: "只读测算 C 盘常见可安全清理大户（微信/QQ 缓存、休眠文件、Windows.old、临时文件、下载目录大安装包），估算可腾出空间，绝不自动删除",
            when: "用户问「C盘满了怎么清」「C盘能安全删什么」「微信占了多少C盘」「怎么给C盘瘦身」时使用",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：totalReclaimableBytes / wechatOnC / items / summary / guidance",
        },
    ]
}

/// 这些目录跳过，理由分别是：
///   Windows / Program Files —— 系统文件，扫了也没用，还会误报
///   $Recycle.Bin —— 回收站，大小不等于实际可释放
///   System Volume Information —— 系统还原点，无权限
///   node_modules —— 数量巨大，扫起来极慢
const SKIP: &[&str] = &[
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "$Recycle.Bin",
    "System Volume Information",
    "node_modules",
    ".git",
];

fn should_skip(name: &str) -> bool {
    SKIP.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// 递归算目录大小，带深度和超时限制。
///
/// 深度上限 3：再深就对用户没意义了，而且会慢到不可接受。
fn dir_bytes(path: &Path, depth: usize, deadline: Instant) -> u64 {
    if depth > 3 || Instant::now() > deadline {
        return 0;
    }
    let rd = match fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => return 0,
    };

    let mut total = 0u64;
    for e in rd.flatten() {
        if Instant::now() > deadline {
            break;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if should_skip(&name) {
            continue;
        }
        let p = e.path();
        match e.metadata() {
            Ok(m) if m.is_dir() => total += dir_bytes(&p, depth + 1, deadline),
            Ok(m) => total += m.len(),
            Err(_) => {}
        }
    }
    total
}

fn validate_path(raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    if !p.is_absolute() {
        return Err("请给绝对路径".into());
    }
    if !p.exists() {
        return Err(format!("路径不存在：{raw}"));
    }
    if !p.is_dir() {
        return Err("这个路径不是目录".into());
    }
    Ok(p)
}

pub fn dir_size(args: &Args) -> Result<Value, String> {
    let raw = args.str("path").ok_or("缺少 path")?;
    let root = validate_path(raw)?;

    // 单次扫描最多 8 秒，慢盘上也不至于卡死
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut entries = Vec::new();
    let mut total = 0u64;

    if let Ok(rd) = fs::read_dir(&root) {
        for e in rd.flatten() {
            if Instant::now() > deadline {
                break;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if should_skip(&name) {
                continue;
            }
            let p = e.path();
            let (bytes, is_dir) = match e.metadata() {
                Ok(m) if m.is_dir() => (dir_bytes(&p, 0, deadline), true),
                Ok(m) => (m.len(), false),
                Err(_) => continue,
            };
            total += bytes;
            entries.push(json!({
                "name": name,
                "bytes": bytes,
                "isDir": is_dir,
            }));
        }
    }

    entries.sort_by_key(|e| {
        std::cmp::Reverse(e.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0))
    });
    // 只回前 30 个，足够定位问题，又不会让模型输出过长
    entries.truncate(30);

    Ok(json!({
        "path": root.display().to_string(),
        "totalBytes": total,
        "entries": entries,
        "truncatedByTimeout": Instant::now() > deadline,
    }))
}

pub fn biggest(args: &Args) -> Result<Value, String> {
    let r = dir_size(args)?;
    let n = args.int_or("n", 10, 1, 50) as usize;

    let mut entries = r.get("entries").cloned().unwrap_or_else(|| json!([]));
    if let Some(arr) = entries.as_array_mut() {
        arr.truncate(n);
    }
    Ok(entries)
}

/// 禁止写/删的受保护系统顶层目录名（不区分大小写）。
const PROTECTED_TOP: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "perflogs",
    "recovery",
];

fn validate_write_dir_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("路径不能为空".into());
    }
    if trimmed.contains("..") {
        return Err("路径不能包含 ..".into());
    }
    let p = PathBuf::from(trimmed);
    if !p.is_absolute() {
        return Err("请提供绝对路径（例如 D:\\123）".into());
    }

    let mut normal_parts: Vec<String> = Vec::new();
    for comp in p.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {}
            Component::Normal(os) => normal_parts.push(os.to_string_lossy().to_string()),
            Component::CurDir | Component::ParentDir => {
                return Err("路径包含非法片段".into());
            }
        }
    }

    if normal_parts.is_empty() {
        return Err("禁止直接操作磁盘根目录".into());
    }

    let first_lower = normal_parts[0].to_ascii_lowercase();
    if PROTECTED_TOP.iter().any(|&s| s == first_lower) {
        return Err(format!("禁止在受保护的系统目录内操作：{trimmed}"));
    }
    // 禁止直接动 C:\Users 或 C:\Users\<用户名> 根，但允许其下的桌面/下载等子目录
    if first_lower == "users" && normal_parts.len() <= 2 {
        return Err(format!("禁止直接操作用户主目录本身：{trimmed}"));
    }

    // 禁止包含 Windows 非法文件名字符（盘符后的部分）
    for seg in &normal_parts {
        if seg.is_empty()
            || seg.ends_with('.')
            || seg.ends_with(' ')
            || seg.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        {
            return Err(format!("文件夹名不合法：{seg}"));
        }
    }

    // 若开启了自定义授权目录白名单，强制校验目标路径落在白名单目录内
    let policy = load_policy();
    if policy.restrict_to_allowed {
        if policy.allowed_dirs.is_empty() {
            return Err("已开启「仅限授权目录」，但白名单为空；请先在设置里添加允许操作的目录".into());
        }
        if !is_path_within_allowed(&p, &policy.allowed_dirs) {
            return Err(format!(
                "路径不在授权目录白名单内，已拦截：{trimmed}（可在设置 → 授权目录中调整）"
            ));
        }
    }

    Ok(p)
}

pub fn exists(args: &Args) -> Result<Value, String> {
    let raw = args.str("path").ok_or("缺少 path")?;
    let p = PathBuf::from(raw.trim());
    if !p.is_absolute() {
        return Err("请给绝对路径".into());
    }
    let ex = p.exists();
    let is_dir = ex && p.is_dir();
    let is_empty = if is_dir {
        fs::read_dir(&p)
            .map(|mut rd| rd.next().is_none())
            .unwrap_or(false)
    } else {
        false
    };
    Ok(json!({
        "path": p.display().to_string(),
        "exists": ex,
        "isDir": is_dir,
        "isEmpty": is_empty,
    }))
}

pub fn mkdir(args: &Args) -> Result<Value, String> {
    let raw = args.str("path").ok_or("缺少 path")?;
    let p = validate_write_dir_path(raw)?;

    if p.exists() {
        if p.is_dir() {
            return Ok(json!({
                "path": p.display().to_string(),
                "created": false,
                "alreadyExists": true,
            }));
        }
        return Err(format!("同名文件已存在，不能创建文件夹：{}", p.display()));
    }

    let parent = p
        .parent()
        .ok_or_else(|| "无法确定上级目录".to_string())?;
    if !parent.exists() || !parent.is_dir() {
        return Err(format!("上级目录不存在：{}", parent.display()));
    }

    fs::create_dir(&p).map_err(|e| format!("创建文件夹失败：{e}"))?;
    Ok(json!({
        "path": p.display().to_string(),
        "created": true,
        "alreadyExists": false,
    }))
}

pub fn rmdir_empty(args: &Args) -> Result<Value, String> {
    let raw = args.str("path").ok_or("缺少 path")?;
    let p = validate_write_dir_path(raw)?;

    if !p.exists() {
        return Err(format!("文件夹不存在：{}", p.display()));
    }
    if !p.is_dir() {
        return Err(format!("这不是文件夹，拒绝删除：{}", p.display()));
    }

    // 二次显式检查是否为空；即使并发变化，std::fs::remove_dir 也会拒绝非空目录
    let mut rd = fs::read_dir(&p).map_err(|e| format!("无法读取文件夹内容：{e}"))?;
    if rd.next().is_some() {
        return Err(format!("文件夹不是空的，为防误删已拒绝：{}", p.display()));
    }
    drop(rd);

    fs::remove_dir(&p).map_err(|e| format!("删除空文件夹失败：{e}"))?;
    Ok(json!({
        "path": p.display().to_string(),
        "removed": true,
    }))
}

fn bounded_dir_bytes(path: &Path, depth: usize, max_depth: usize, deadline: Instant) -> u64 {
    if depth > max_depth || Instant::now() > deadline {
        return 0;
    }
    let rd = match fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    let mut total = 0u64;
    for e in rd.flatten() {
        if Instant::now() > deadline {
            break;
        }
        let p = e.path();
        match e.metadata() {
            Ok(m) if m.is_dir() => total += bounded_dir_bytes(&p, depth + 1, max_depth, deadline),
            Ok(m) => total += m.len(),
            Err(_) => {}
        }
    }
    total
}

fn scan_downloads_large_files(downloads: &Path, deadline: Instant) -> (u64, usize) {
    let rd = match fs::read_dir(downloads) {
        Ok(r) => r,
        Err(_) => return (0, 0),
    };
    const MIN_BYTES: u64 = 50 * 1024 * 1024;
    let mut total = 0u64;
    let mut count = 0usize;
    for e in rd.flatten() {
        if Instant::now() > deadline {
            break;
        }
        if let Ok(m) = e.metadata() {
            if !m.is_file() || m.len() < MIN_BYTES {
                continue;
            }
            let ext = e
                .path()
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "exe" | "msi" | "zip" | "rar" | "7z" | "iso" | "cab") {
                total += m.len();
                count += 1;
            }
        }
    }
    (total, count)
}

/// 纯函数：汇总 C 盘安全可清理项，按体积降序排列并生成人话摘要与安全指引。
pub fn evaluate_c_drive_audit(mut raw_items: Vec<Value>, wechat_on_c: bool) -> Value {
    raw_items.retain(|it| it.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0) > 0);
    raw_items.sort_by(|a, b| {
        let ba = a.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0);
        let bb = b.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0);
        bb.cmp(&ba)
    });

    let total_reclaimable: u64 = raw_items
        .iter()
        .filter(|it| it.get("safeReclaim").and_then(|v| v.as_bool()).unwrap_or(true))
        .map(|it| it.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0))
        .sum();

    let total_gb = total_reclaimable as f64 / (1024.0 * 1024.0 * 1024.0);
    let summary = if raw_items.is_empty() {
        "未在 C 盘发现明显的微信缓存、旧系统或大型临时垃圾，平时空间占用较干净。".to_string()
    } else if total_gb >= 1.0 {
        format!(
            "查出 {} 类 C 盘可安全瘦身大户，合计约可腾出 {:.1} GB（只读测算，未删任何文件）。",
            raw_items.len(),
            total_gb
        )
    } else {
        let total_mb = total_reclaimable as f64 / (1024.0 * 1024.0);
        format!(
            "查出 {} 类常见缓存项，合计约 {:.0} MB，当前不算严重（只读测算，未删任何文件）。",
            raw_items.len(),
            total_mb
        )
    };

    let mut guidance = Vec::new();
    if wechat_on_c {
        guidance.push("微信聊天文件目前存在 C 盘：在微信「设置 → 文件管理 → 更改」里无损搬去 D 盘最治本。");
    }
    guidance.push("系统临时文件、回收站与旧系统（Windows.old）优先用 Windows 自带「存储感知」清理，不要装第三方「一键清 C 盘」。");
    guidance.push("下载目录里已安装完的大型 .exe/.zip/.iso 安装包确认不用后可手动移走或删除。");

    json!({
        "totalReclaimableBytes": total_reclaimable,
        "totalReclaimableGB": (total_gb * 100.0).round() / 100.0,
        "wechatOnC": wechat_on_c,
        "items": raw_items,
        "summary": summary,
        "guidance": guidance,
    })
}

pub fn c_drive_audit(_: &Args) -> Result<Value, String> {
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let temp_dir = std::env::var("TEMP").unwrap_or_default();
    let mut items: Vec<Value> = Vec::new();
    let mut wechat_on_c = false;

    // 1. 微信聊天记录（WeChat 3.x / Weixin 4.x 默认在 Documents 下）
    if !profile.is_empty() {
        let docs = PathBuf::from(&profile).join("Documents");
        let mut wx_bytes = 0u64;
        for folder in ["WeChat Files", "xwechat_files"] {
            let p = docs.join(folder);
            if p.is_dir() {
                wx_bytes += bounded_dir_bytes(&p, 0, 5, Instant::now() + Duration::from_millis(650));
            }
        }
        if wx_bytes > 10 * 1024 * 1024 {
            wechat_on_c = profile.to_ascii_uppercase().starts_with("C:");
            items.push(json!({
                "id": "wechat_files",
                "label": "微信聊天文件与缓存（C 盘文档目录）",
                "bytes": wx_bytes,
                "safeReclaim": true,
                "action": "在微信「设置 → 文件管理」把默认目录改到 D 盘，并用内置存储空间管理清理过期视频",
            }));
        }

        // 2. QQ 聊天文件
        let qq_dir = docs.join("Tencent Files");
        if qq_dir.is_dir() {
            let qq_bytes = bounded_dir_bytes(&qq_dir, 0, 5, Instant::now() + Duration::from_millis(450));
            if qq_bytes > 10 * 1024 * 1024 {
                items.push(json!({
                    "id": "qq_files",
                    "label": "QQ 聊天记录与图片缓存（C 盘文档目录）",
                    "bytes": qq_bytes,
                    "safeReclaim": true,
                    "action": "在 QQ「设置 → 文件管理」修改保存路径到 D 盘并清理缓存",
                }));
            }
        }

        // 3. 下载目录中的大型安装包（>= 50MB）
        let dl_dir = PathBuf::from(&profile).join("Downloads");
        if dl_dir.is_dir() {
            let (dl_bytes, dl_count) =
                scan_downloads_large_files(&dl_dir, Instant::now() + Duration::from_millis(350));
            if dl_bytes > 0 {
                items.push(json!({
                    "id": "downloads_installers",
                    "label": format!("下载目录大型安装包/压缩包（{} 个 ≥50MB 文件）", dl_count),
                    "bytes": dl_bytes,
                    "safeReclaim": true,
                    "action": "打开「下载」文件夹，把已经装完软件留下的旧 .exe / .zip / .iso 删掉",
                }));
            }
        }
    }

    // 4. 休眠文件 C:\hiberfil.sys
    if let Ok(m) = fs::metadata(Path::new(r"C:\hiberfil.sys")) {
        if m.len() > 0 {
            items.push(json!({
                "id": "hiberfil",
                "label": "系统休眠文件（C:\\hiberfil.sys）",
                "bytes": m.len(),
                "safeReclaim": true,
                "action": "如果平时不用「休眠」（只用关机或睡眠），可用管理员命令行执行 powercfg /h off 安全释放",
            }));
        }
    }

    // 5. 旧系统备份 C:\Windows.old
    let win_old = Path::new(r"C:\Windows.old");
    if win_old.is_dir() {
        let old_bytes = bounded_dir_bytes(win_old, 0, 4, Instant::now() + Duration::from_millis(550));
        if old_bytes > 0 {
            items.push(json!({
                "id": "windows_old",
                "label": "旧版 Windows 备份（C:\\Windows.old）",
                "bytes": old_bytes,
                "safeReclaim": true,
                "action": "确认不需要回退旧系统后，在「设置 → 系统 → 存储 → 临时文件」里勾选清理",
            }));
        }
    }

    // 6. 当前用户临时目录 %TEMP%
    if !temp_dir.is_empty() {
        let tp = PathBuf::from(&temp_dir);
        if tp.is_dir() {
            let t_bytes = bounded_dir_bytes(&tp, 0, 4, Instant::now() + Duration::from_millis(450));
            if t_bytes > 20 * 1024 * 1024 {
                items.push(json!({
                    "id": "user_temp",
                    "label": "当前用户临时文件（AppData\\Local\\Temp）",
                    "bytes": t_bytes,
                    "safeReclaim": true,
                    "action": "通过 Windows「存储感知 → 临时文件」一键安全清理",
                }));
            }
        }
    }

    // 7. 系统更新下载缓存 C:\Windows\SoftwareDistribution\Download
    let wu_dl = Path::new(r"C:\Windows\SoftwareDistribution\Download");
    if wu_dl.is_dir() {
        let wu_bytes = bounded_dir_bytes(wu_dl, 0, 4, Instant::now() + Duration::from_millis(350));
        if wu_bytes > 50 * 1024 * 1024 {
            items.push(json!({
                "id": "windows_update_cache",
                "label": "Windows 更新下载缓存",
                "bytes": wu_bytes,
                "safeReclaim": true,
                "action": "通过「设置 → 系统 → 存储 → 临时文件 → Windows 更新清理」安全释放",
            }));
        }
    }

    Ok(evaluate_c_drive_audit(items, wechat_on_c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 系统目录要被跳过() {
        assert!(should_skip("Windows"));
        assert!(should_skip("windows"));
        assert!(should_skip("$Recycle.Bin"));
        assert!(!should_skip("Downloads"));
    }

    #[test]
    fn c盘瘦身汇总按体积排序并计算总量() {
        let out = evaluate_c_drive_audit(
            vec![
                json!({"id": "temp", "label": "临时文件", "bytes": 500_u64 * 1024 * 1024, "safeReclaim": true}),
                json!({"id": "wechat", "label": "微信缓存", "bytes": 2_u64 * 1024 * 1024 * 1024, "safeReclaim": true}),
                json!({"id": "zero", "label": "空项", "bytes": 0_u64, "safeReclaim": true}),
            ],
            true,
        );
        assert_eq!(out["items"].as_array().unwrap().len(), 2);
        assert_eq!(out["items"][0]["id"], "wechat");
        assert_eq!(out["wechatOnC"], true);
        assert!(out["totalReclaimableGB"].as_f64().unwrap() > 2.4);
        assert!(out["summary"].as_str().unwrap().contains("2.5 GB"));
    }

    #[test]
    fn c盘瘦身空数据或无权限降级不崩() {
        let out = evaluate_c_drive_audit(vec![], false);
        assert_eq!(out["items"].as_array().unwrap().len(), 0);
        assert_eq!(out["totalReclaimableBytes"], 0);
        assert_eq!(out["totalReclaimableGB"], 0.0);
        assert_eq!(out["wechatOnC"], false);
        assert!(out["summary"].as_str().unwrap().contains("未在 C 盘发现"));
        assert!(!out["guidance"].as_array().unwrap().iter().any(|g| g.as_str().unwrap_or("").contains("微信聊天文件")));
    }

    #[test]
    fn c盘瘦身异常脏字段与负数边界处理() {
        let out = evaluate_c_drive_audit(
            vec![
                json!({"id": "neg", "label": "负数脏值", "bytes": -1024}),
                json!({"id": "str", "label": "字符串脏值", "bytes": "999999999"}),
                json!({"id": "missing"}),
                json!(null),
                json!({"id": "unsafe", "label": "不可安全删", "bytes": 1024_u64 * 1024 * 600, "safeReclaim": false}),
                json!({"id": "valid", "label": "有效缓存", "bytes": 1024_u64 * 1024 * 256, "safeReclaim": true}),
            ],
            false,
        );
        assert_eq!(out["items"].as_array().unwrap().len(), 2);
        assert_eq!(out["totalReclaimableBytes"], 1024_u64 * 1024 * 256);
        assert!(out["summary"].as_str().unwrap().contains("256 MB"));
    }

    #[test]
    fn 相对路径要被拒绝() {
        assert!(validate_path("relative/path").is_err());
    }

    #[test]
    fn 不存在的路径要被拒绝() {
        assert!(validate_path("C:\\this\\does\\not\\exist\\xyz").is_err());
    }

    #[test]
    fn 写删护栏拒绝盘符根和系统目录() {
        assert!(validate_write_dir_path("D:\\").is_err());
        assert!(validate_write_dir_path("C:\\Windows\\test123").is_err());
        assert!(validate_write_dir_path("C:\\Program Files\\abc").is_err());
        assert!(validate_write_dir_path("C:\\Users").is_err());
        assert!(validate_write_dir_path("C:\\Users\\demo").is_err());
        assert!(validate_write_dir_path("D:\\foo\\..\\bar").is_err());
        assert!(validate_write_dir_path("D:\\123").is_ok());
        assert!(validate_write_dir_path("C:\\Users\\demo\\Desktop\\123").is_ok());
    }

    #[test]
    fn 目录白名单边界精确匹配不误放行前缀() {
        let allowed = vec!["D:\\123".to_string(), "D:\\test_dir\\".to_string()];
        assert!(is_path_within_allowed(Path::new("D:\\123"), &allowed));
        assert!(is_path_within_allowed(Path::new("d:\\123\\sub"), &allowed));
        assert!(is_path_within_allowed(Path::new("D:\\test_dir\\a"), &allowed));
        assert!(!is_path_within_allowed(Path::new("D:\\1234"), &allowed));
        assert!(!is_path_within_allowed(Path::new("E:\\123"), &allowed));
    }

    #[test]
    fn 空目录创建检查删除闭环且非空拒绝() {
        let base = std::env::temp_dir().join(format!("local_ai_helper_fs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let target = base.join("123");
        let t_str = target.to_string_lossy().to_string();

        // 创建
        let mk = mkdir(&Args::new(json!({ "path": t_str }))).unwrap();
        assert_eq!(mk["created"], true);

        // 检查存在且为空
        let ex = exists(&Args::new(json!({ "path": t_str }))).unwrap();
        assert_eq!(ex["exists"], true);
        assert_eq!(ex["isDir"], true);
        assert_eq!(ex["isEmpty"], true);

        // 放入一个文件，验证非空必拒
        let inner = target.join("a.txt");
        fs::write(&inner, b"hi").unwrap();
        let deny = rmdir_empty(&Args::new(json!({ "path": t_str })));
        assert!(deny.is_err());
        assert!(deny.unwrap_err().contains("不是空的"));

        // 删掉内部文件后再删空目录 -> 成功
        fs::remove_file(&inner).unwrap();
        let rm = rmdir_empty(&Args::new(json!({ "path": t_str }))).unwrap();
        assert_eq!(rm["removed"], true);
        assert!(!target.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
