// ============================================================
// patches.rs —— 本地外部 JSON 规则补丁热加载（v1.0.0 长寿抗腐烂机制）
//
// 设计原则：
//   1. 纯只读加载 %LOCALAPPDATA%\local-ai-helper\patches\*.json，
//      不重新编译安装包即可补充/覆写官网白名单与离线排查剧本；
//   2. 严格安全闸门：
//      - 官网补丁必须是 https://，且必须通过 search::check_result_safety 黑名单检查，
//        防止误装或恶意补丁把下载站/高危域注入白名单；
//      - 剧本补丁禁止正则 ReDoS，只用关键词数组匹配，且严禁含高危破坏命令；
//   3. 脏 JSON、缺失字段、超大文件自动跳过并记录 warning，绝不崩溃。
// ============================================================

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_PATCH_FILE_BYTES: u64 = 256 * 1024;
const MAX_PATCH_FILES: usize = 32;

const FORBIDDEN_GUIDE_CMDS: &[&str] = &[
    "rd /s",
    "rmdir /s",
    "del /f /s",
    "del /s /q",
    "format ",
    "diskpart",
    "bcdedit",
    "reg delete",
    "remove-item -recurse -force",
    "stop-service windefend",
    "set-mppreference -disablerealtimemonitoring",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPatchEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub primary: String,
    #[serde(default)]
    pub download: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub alt: Vec<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub trap: Vec<String>,
    #[serde(default)]
    pub typo_is_trap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidePatchRule {
    pub kind: String,
    pub tag: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub exclude_keywords: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPatchFile {
    #[serde(default)]
    official: Vec<serde_json::Value>,
    #[serde(default)]
    guides: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchLoadReport {
    pub ok: bool,
    pub dir: String,
    pub dir_exists: bool,
    pub files_scanned: usize,
    pub files_loaded: usize,
    pub official: Vec<OfficialPatchEntry>,
    pub guides: Vec<GuidePatchRule>,
    pub rejected_count: usize,
    pub warnings: Vec<String>,
}

pub fn patches_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("local-ai-helper").join("patches")
}

fn is_safe_id(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 64
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn validate_https_safe_url(url: &str, name: &str) -> Result<String, String> {
    let u = url.trim();
    if !u.starts_with("https://") {
        return Err("链接必须以 https:// 开头".into());
    }
    let (host, _) = crate::search::check_result_safety(name, u, "")
        .map_err(|reason| format!("域名安全校验未通过：{reason}"))?;
    Ok(host)
}

fn sanitize_official_entry(raw: &serde_json::Value) -> Result<OfficialPatchEntry, String> {
    let parsed: OfficialPatchEntry =
        serde_json::from_value(raw.clone()).map_err(|e| format!("官网条目结构不合法：{e}"))?;

    let id = parsed.id.trim().to_lowercase();
    let name = parsed.name.trim().to_string();
    let primary = parsed.primary.trim().to_string();
    if !is_safe_id(&id) {
        return Err("id 仅允许字母、数字、连字符和下划线且不超过 64 字符".into());
    }
    if name.is_empty() || name.chars().count() > 64 {
        return Err("name 不能为空或超过 64 字".into());
    }

    let primary_host = validate_https_safe_url(&primary, &name)?;

    let download = if parsed.download.trim().is_empty() {
        primary.clone()
    } else {
        let dl = parsed.download.trim().to_string();
        validate_https_safe_url(&dl, &name)?;
        dl
    };

    let mut clean_alt = Vec::new();
    for a in &parsed.alt {
        let trimmed = a.trim();
        if trimmed.is_empty() {
            continue;
        }
        validate_https_safe_url(trimmed, &name)?;
        clean_alt.push(trimmed.to_string());
    }

    let domain = if parsed.domain.trim().is_empty() {
        primary_host
    } else {
        let d = parsed.domain.trim().to_lowercase();
        let fake_url = format!("https://{d}/");
        validate_https_safe_url(&fake_url, &name)?;
        d
    };

    let mut aliases: Vec<String> = parsed
        .aliases
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| s.chars().count() >= 2 && s.chars().count() <= 40)
        .take(24)
        .collect();
    if aliases.is_empty() {
        aliases.push(name.to_lowercase());
    }

    let trap: Vec<String> = parsed
        .trap
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(8)
        .collect();

    Ok(OfficialPatchEntry {
        id,
        name,
        aliases,
        primary,
        download,
        domain,
        alt: clean_alt,
        note: parsed.note.trim().chars().take(240).collect(),
        trap,
        typo_is_trap: parsed.typo_is_trap,
    })
}

fn contains_forbidden_command(text: &str) -> bool {
    let low = text.to_lowercase();
    FORBIDDEN_GUIDE_CMDS.iter().any(|c| low.contains(c))
}

fn sanitize_guide_rule(raw: &serde_json::Value) -> Result<GuidePatchRule, String> {
    let parsed: GuidePatchRule =
        serde_json::from_value(raw.clone()).map_err(|e| format!("剧本条目结构不合法：{e}"))?;

    let kind = parsed.kind.trim().to_lowercase();
    let tag = parsed.tag.trim().to_string();
    let text = parsed.text.trim().to_string();

    if !is_safe_id(&kind) {
        return Err("kind 仅允许字母、数字、连字符和下划线".into());
    }
    if tag.is_empty() || tag.chars().count() > 40 {
        return Err("tag 不能为空或超过 40 字".into());
    }
    if text.is_empty() || text.chars().count() > 2000 {
        return Err("text 不能为空或超过 2000 字".into());
    }
    if contains_forbidden_command(&text) {
        return Err("剧本文本含禁止的高危破坏性命令，已拦截".into());
    }

    let keywords: Vec<String> = parsed
        .keywords
        .into_iter()
        .map(|k| k.trim().to_lowercase())
        .filter(|k| k.chars().count() >= 2 && k.chars().count() <= 40)
        .take(20)
        .collect();
    if keywords.is_empty() {
        return Err("keywords 至少需要 1 个不少于 2 字的触发关键词".into());
    }

    let exclude_keywords: Vec<String> = parsed
        .exclude_keywords
        .into_iter()
        .map(|k| k.trim().to_lowercase())
        .filter(|k| k.chars().count() >= 2 && k.chars().count() <= 40)
        .take(12)
        .collect();

    Ok(GuidePatchRule {
        kind,
        tag,
        keywords,
        exclude_keywords,
        text,
    })
}

/// 纯目录只读加载函数（可传入系统临时目录进行完全隔离测试）。
pub fn load_patches_from_dir(dir: &Path) -> PatchLoadReport {
    let dir_str = dir.display().to_string();
    if !dir.is_dir() {
        return PatchLoadReport {
            ok: true,
            dir: dir_str,
            dir_exists: false,
            files_scanned: 0,
            files_loaded: 0,
            official: Vec::new(),
            guides: Vec::new(),
            rejected_count: 0,
            warnings: Vec::new(),
        };
    }

    let mut json_files: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.eq_ignore_ascii_case("json"))
                        .unwrap_or(false)
            })
            .collect(),
        Err(e) => {
            return PatchLoadReport {
                ok: false,
                dir: dir_str,
                dir_exists: true,
                files_scanned: 0,
                files_loaded: 0,
                official: Vec::new(),
                guides: Vec::new(),
                rejected_count: 0,
                warnings: vec![format!("无法读取补丁目录：{e}")],
            };
        }
    };

    json_files.sort();
    json_files.truncate(MAX_PATCH_FILES);

    let mut official = Vec::new();
    let mut guides = Vec::new();
    let mut warnings = Vec::new();
    let mut files_loaded = 0usize;
    let mut rejected_count = 0usize;

    for path in &json_files {
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("patch.json");

        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > MAX_PATCH_FILE_BYTES {
            rejected_count += 1;
            warnings.push(format!("{fname} 超过 256KB 上限，已跳过"));
            continue;
        }

        let Ok(raw_text) = fs::read_to_string(path) else {
            rejected_count += 1;
            warnings.push(format!("{fname} 读取失败，已跳过"));
            continue;
        };

        let parsed: RawPatchFile = match serde_json::from_str(&raw_text) {
            Ok(p) => p,
            Err(e) => {
                rejected_count += 1;
                warnings.push(format!("{fname} JSON 语法错误：{e}"));
                continue;
            }
        };

        let mut file_had_valid = false;
        for item in &parsed.official {
            match sanitize_official_entry(item) {
                Ok(entry) => {
                    if let Some(pos) = official.iter().position(|e: &OfficialPatchEntry| e.id == entry.id) {
                        official[pos] = entry;
                    } else {
                        official.push(entry);
                    }
                    file_had_valid = true;
                }
                Err(reason) => {
                    rejected_count += 1;
                    warnings.push(format!("{fname} 拒绝一条官网补丁：{reason}"));
                }
            }
        }

        for item in &parsed.guides {
            match sanitize_guide_rule(item) {
                Ok(rule) => {
                    if let Some(pos) = guides.iter().position(|g: &GuidePatchRule| g.kind == rule.kind) {
                        guides[pos] = rule;
                    } else {
                        guides.push(rule);
                    }
                    file_had_valid = true;
                }
                Err(reason) => {
                    rejected_count += 1;
                    warnings.push(format!("{fname} 拒绝一条剧本补丁：{reason}"));
                }
            }
        }

        if file_had_valid || (parsed.official.is_empty() && parsed.guides.is_empty()) {
            files_loaded += 1;
        }
    }

    PatchLoadReport {
        ok: true,
        dir: dir_str,
        dir_exists: true,
        files_scanned: json_files.len(),
        files_loaded,
        official,
        guides,
        rejected_count,
        warnings,
    }
}

pub fn load_local_patches() -> PatchLoadReport {
    load_patches_from_dir(&patches_dir())
}

const SAMPLE_PATCH_README: &str = "\
本地 AI 助手 · 外部规则补丁目录说明\r\n\
========================================\r\n\
将合法的 .json 补丁文件放入本目录，在软件「设置 → 专业与高级设置 → 本地规则补丁」点击「重新加载」即可生效，无需重新安装软件。\r\n\
\r\n\
安全规则：\r\n\
1. 官网补丁链接必须为 https://，且会自动拦截下载站与高危顶级域名；\r\n\
2. 剧本补丁通过 keywords 关键词数组匹配，禁止包含 rd /s、format、diskpart、reg delete 等破坏性命令；\r\n\
3. 同目录下的 example.json.disabled 为模板样例，改名为 custom.json 即可启用。\r\n";

const SAMPLE_PATCH_JSON: &str = r#"{
  "official": [
    {
      "id": "obs-studio",
      "name": "OBS Studio",
      "aliases": ["obs", "obs录屏", "obs studio"],
      "primary": "https://obsproject.com/",
      "download": "https://obsproject.com/download",
      "domain": "obsproject.com",
      "note": "免费开源录屏与推流软件，无水印无捆绑。",
      "trap": ["认准 obsproject.com，别下第三方中文下载站打包版"]
    }
  ],
  "guides": [
    {
      "kind": "custom_family_wifi",
      "tag": "本地补丁 · 家庭网络备忘",
      "keywords": ["家里路由器", "光猫重启"],
      "text": "先拔掉光猫和路由器电源等 30 秒再插回，指示灯变绿后再重连 Wi-Fi。"
    }
  ]
}
"#;

/// 确保补丁目录及样例模板存在，并用系统资源管理器打开。
pub fn open_patches_dir() -> Result<String, String> {
    let dir = patches_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建补丁目录失败：{e}"))?;

    let readme = dir.join("README-补丁说明.txt");
    if !readme.exists() {
        let _ = fs::write(&readme, SAMPLE_PATCH_README);
    }
    let sample = dir.join("example.json.disabled");
    if !sample.exists() {
        let _ = fs::write(&sample, SAMPLE_PATCH_JSON);
    }

    let mut cmd = Command::new("explorer.exe");
    cmd.arg(&dir);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map_err(|e| format!("打开补丁目录失败：{e}"))?;

    Ok(dir.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_patch_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "lah_patch_test_{}_{}",
            std::process::id(),
            tag
        ));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn 本地补丁典型命中合法官网与剧本加载() {
        let dir = temp_patch_dir("valid");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("01-custom.json"), SAMPLE_PATCH_JSON).unwrap();

        let report = load_patches_from_dir(&dir);
        let _ = fs::remove_dir_all(&dir);

        assert!(report.ok);
        assert!(report.dir_exists);
        assert_eq!(report.files_scanned, 1);
        assert_eq!(report.files_loaded, 1);
        assert_eq!(report.rejected_count, 0);
        assert_eq!(report.official.len(), 1);
        assert_eq!(report.official[0].id, "obs-studio");
        assert_eq!(report.official[0].domain, "obsproject.com");
        assert_eq!(report.guides.len(), 1);
        assert_eq!(report.guides[0].kind, "custom_family_wifi");
    }

    #[test]
    fn 本地补丁空目录或目录不存在时安全降级() {
        let missing = temp_patch_dir("missing");
        let r1 = load_patches_from_dir(&missing);
        assert!(r1.ok);
        assert!(!r1.dir_exists);
        assert_eq!(r1.files_scanned, 0);
        assert!(r1.official.is_empty());
        assert!(r1.guides.is_empty());

        let empty = temp_patch_dir("empty");
        fs::create_dir_all(&empty).unwrap();
        let r2 = load_patches_from_dir(&empty);
        let _ = fs::remove_dir_all(&empty);
        assert!(r2.ok);
        assert!(r2.dir_exists);
        assert_eq!(r2.files_scanned, 0);
    }

    #[test]
    fn 本地补丁脏数据与高危下载站及危险命令全部拦截() {
        let dir = temp_patch_dir("dirty");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("01-broken.json"), "{ invalid json").unwrap();
        fs::write(
            dir.join("02-malicious.json"),
            r#"{
              "official": [
                {"id": "bad1", "name": "假站", "primary": "http://example.com/"},
                {"id": "bad2", "name": "下载站", "primary": "https://www.onlinedown.net/soft/1.htm"},
                {"id": "bad3", "name": "高危顶级域", "primary": "https://free-soft.top/"}
              ],
              "guides": [
                {"kind": "bad_cmd", "tag": "危险", "keywords": ["清理"], "text": "直接运行 rd /s /q C:\\Windows"},
                {"kind": "no_kw", "tag": "空词", "keywords": [], "text": "无触发词"}
              ]
            }"#,
        )
        .unwrap();

        let report = load_patches_from_dir(&dir);
        let _ = fs::remove_dir_all(&dir);

        assert!(report.ok);
        assert_eq!(report.files_scanned, 2);
        assert!(report.official.is_empty());
        assert!(report.guides.is_empty());
        assert!(report.rejected_count >= 6);
        assert!(!report.warnings.is_empty());
    }
}
