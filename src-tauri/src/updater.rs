// ============================================================
// updater.rs —— 轻量内置检查更新与在线更新（GitHub Releases + 国内镜像回退）
//
// 架构特性（零服务器、零签名私钥、零额外 crate 依赖）：
//   1. 自动识别运行形态（安装版 Installed / 便携版 Portable）：
//      - 同目录存在 uninstall.exe，或位于 AppData\Local\<App> / Program Files → 安装版；
//      - 其余路径 → 便携版；自动匹配对应 Release 资产（*-setup.exe / *portable*.zip）。
//   2. 克制版本检查：
//      - 请求 GitHub Releases latest API（支持可选自定义源覆盖），做 SemVer 语义化比对；
//      - 启动延迟静默检查与「优先使用国内加速镜像」开关均持久化保存在 update.json；
//      - 绝不弹窗打断，绝不静默自动下载或重启，仅在明确点击「立即下载并更新」后执行。
//   3. 国内加速镜像 ↔ GitHub 原链双向自动回退 + 强制 SHA-256 校验（红线）：
//      - 公网仅允许 https://（仅本地测试 127.0.0.1 / localhost 允许 http://）；
//      - 勾选国内镜像：镜像前缀 → 失败自动切回原链；未勾选：原链 → 失败自动切镜像；
//      - 解析 SHA256SUMS.txt 兼容 UTF-8 BOM、多空格、* 前缀与大小写文件名；
//      - 下载后强制魔数（MZ / PK）+ 纯 Rust FIPS 180-4 流式 SHA-256 校验；
//        找不到校验项或哈希不匹配，立即删除临时文件并中止，绝不执行脏包。
//   4. 双形态无黑框安装与自动重启（Windows，全程 CREATE_NO_WINDOW / -WindowStyle Hidden）：
//      - 安装版：停 llama-server → 后台静默脚本等旧 PID 退出 → setup.exe /S → 自动重启新版；
//      - 便携版：解压至临时 staging 目录并核验主程序 exe 存在 → 停 llama-server →
//        后台静默脚本等旧 PID 退出 → 覆盖应用目录 → 清理临时目录并自动重启新版。
// ============================================================

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const GITHUB_OWNER: &str = "SparkforDream";
pub const GITHUB_REPO: &str = "local-ai-helper-tauri";
pub const LANZOU_URL: &str = "https://wwblz.lanzouu.com/b01i61inji";
pub const LANZOU_CODE: &str = "11";
pub const GITHUB_RELEASES_URL: &str =
    "https://github.com/SparkforDream/local-ai-helper-tauri/releases/latest";
const GITHUB_API_LATEST: &str =
    "https://api.github.com/repos/SparkforDream/local-ai-helper-tauri/releases/latest";

/// 国内公共加速镜像前缀（按顺序自动回退；仅用于 GitHub 下载链接，且下载后强制 SHA-256 校验）。
pub const MIRROR_PREFIXES: &[&str] = &[
    "https://gh-proxy.com/",
    "https://ghfast.top/",
];

// ============================================================
// 纯 Rust FIPS 180-4 流式 SHA-256（零外部 crate 依赖）
// ============================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let next = [a, b, c, d, e, f, g, h];
        for i in 0..8 {
            self.state[i] = self.state[i].wrapping_add(next[i]);
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[..64]);
            self.compress(&blk);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let total_bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let blk = self.buf;
            self.compress(&blk);
            self.buf = [0u8; 64];
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let blk = self.buf;
        self.compress(&blk);

        let mut out = String::with_capacity(64);
        for word in self.state {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }
}

pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize_hex()
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("无法打开更新包计算哈希：{e}"))?;
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 65536];
    loop {
        let n = f
            .read(&mut chunk)
            .map_err(|e| format!("读取更新包失败：{e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(hasher.finalize_hex())
}

// ============================================================
// 运行形态识别（安装版 / 便携版）与配置持久化
// ============================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Installed,
    Portable,
}

impl InstallMode {
    pub fn label(self) -> &'static str {
        match self {
            InstallMode::Installed => "安装版",
            InstallMode::Portable => "便携版",
        }
    }
}

/// 根据当前可执行文件路径自动判断运行形态：
/// 1) 同目录存在 uninstall.exe（NSIS 卸载器）→ 安装版；
/// 2) 位于 AppData\Local\<App> 或 Program Files → 安装版；
/// 3) 其他目录 → 便携版。
pub fn detect_install_mode(exe_path: &Path) -> InstallMode {
    if let Some(dir) = exe_path.parent() {
        if dir.join("uninstall.exe").is_file() || dir.join("Uninstall.exe").is_file() {
            return InstallMode::Installed;
        }
    }
    let normalized = exe_path.to_string_lossy().replace('/', "\\").to_lowercase();
    if normalized.contains("\\appdata\\local\\")
        || normalized.contains("\\program files\\")
        || normalized.contains("\\program files (x86)\\")
    {
        return InstallMode::Installed;
    }
    InstallMode::Portable
}

pub fn current_install_mode() -> InstallMode {
    match std::env::current_exe() {
        Ok(p) => detect_install_mode(&p),
        Err(_) => InstallMode::Installed,
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConfig {
    /// 启动 3 秒后后台静默检查更新（绝不弹窗、绝不自动下载）
    #[serde(default = "default_true")]
    pub auto_check_on_startup: bool,
    /// 优先使用国内加速镜像（失败自动回退 GitHub 原链；关闭时则原链优先失败切镜像）
    #[serde(default = "default_true")]
    pub prefer_mirror: bool,
    /// 可选自定义更新源根地址（留空默认直连 GitHub Releases + 国内镜像自动回退）
    #[serde(default)]
    pub custom_base_url: String,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            auto_check_on_startup: true,
            prefer_mirror: true,
            custom_base_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sha256Entry {
    pub sha256: String,
    pub filename: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
struct ReadyPackage {
    path: PathBuf,
    expected_sha256: String,
    version: String,
    mode: InstallMode,
}

static ACTIVE_CANCEL: OnceLock<Mutex<Option<Arc<AtomicBool>>>> = OnceLock::new();
static READY_PACKAGE: OnceLock<Mutex<Option<ReadyPackage>>> = OnceLock::new();

fn active_cancel_slot() -> &'static Mutex<Option<Arc<AtomicBool>>> {
    ACTIVE_CANCEL.get_or_init(|| Mutex::new(None))
}

fn ready_package_slot() -> &'static Mutex<Option<ReadyPackage>> {
    READY_PACKAGE.get_or_init(|| Mutex::new(None))
}

fn config_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("local-ai-helper").join("update.json")
}

pub fn load_config() -> UpdateConfig {
    let Ok(raw) = fs::read_to_string(config_path()) else {
        return UpdateConfig::default();
    };
    serde_json::from_str::<UpdateConfig>(&raw).unwrap_or_default()
}

pub fn save_config(cfg: UpdateConfig) -> Result<UpdateConfig, String> {
    let trimmed = cfg.custom_base_url.trim().trim_end_matches('/').to_string();
    let cleaned = if trimmed.is_empty() {
        String::new()
    } else {
        validate_update_url(&trimmed)?
    };
    let next = UpdateConfig {
        auto_check_on_startup: cfg.auto_check_on_startup,
        prefer_mirror: cfg.prefer_mirror,
        custom_base_url: cleaned,
    };
    let p = config_path();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let body = serde_json::to_string_pretty(&next).map_err(|e| format!("序列化失败：{e}"))?;
    fs::write(&p, body).map_err(|e| format!("写入更新配置失败：{e}"))?;
    Ok(next)
}

// ============================================================
// 纯逻辑校验、SemVer、SHA256SUMS.txt 解析、资产匹配与镜像回退
// ============================================================

pub fn is_loopback_http(url: &str) -> bool {
    let low = url.to_lowercase();
    low.starts_with("http://127.0.0.1:")
        || low.starts_with("http://127.0.0.1/")
        || low.starts_with("http://localhost:")
        || low.starts_with("http://localhost/")
}

/// 校验更新源 URL：公网强制 https://，仅环回地址允许 http://（供本机联调与自动化测试）。
pub fn validate_update_url(raw: &str) -> Result<String, String> {
    let u = raw.trim().trim_end_matches('/');
    if u.is_empty() {
        return Err("更新源地址不能为空".into());
    }
    if u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("更新源地址不能包含空白或控制字符".into());
    }
    if u.starts_with("https://") || is_loopback_http(u) {
        Ok(u.to_string())
    } else {
        Err("公网更新源必须使用 https://（仅本机 127.0.0.1 / localhost 联调允许 http://）".into())
    }
}

pub fn is_safe_asset_filename(name: &str) -> bool {
    let n = name.trim();
    let low = n.to_lowercase();
    !n.is_empty()
        && n.len() <= 160
        && !n.contains("..")
        && !n.contains('/')
        && !n.contains('\\')
        && !n.contains(':')
        && (low.ends_with(".exe") || low.ends_with(".zip"))
}

pub fn extract_version_from_filename(filename: &str) -> Option<String> {
    for seg in filename.split(['_', '-', ' ']) {
        let clean = seg.trim_start_matches(['v', 'V']);
        if parse_semver_tuple(clean).is_some() {
            return Some(clean.to_string());
        }
    }
    None
}

pub fn parse_semver_tuple(v: &str) -> Option<(u64, u64, u64)> {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_semver(current: &str, latest: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// 解析标准 GNU sha256sum 文本：
/// 兼容 UTF-8 BOM、多空格、`*` 二进制前缀、大小写十六进制与文件名；
/// 自动拒绝含 `..` 或路径分隔符的异常文件名。
pub fn parse_sha256sums(raw: &str) -> Vec<Sha256Entry> {
    let cleaned_raw = raw.trim_start_matches('\u{feff}');
    let mut out = Vec::new();
    for line in cleaned_raw.lines() {
        let t = line.trim().trim_start_matches('\u{feff}');
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let mut split = t.splitn(2, |c: char| c.is_whitespace());
        let Some(hash_raw) = split.next() else {
            continue;
        };
        let Some(rest) = split.next() else {
            continue;
        };
        let hash = hash_raw.trim().to_lowercase();
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let filename = rest.trim().trim_start_matches('*').trim().to_string();
        if !is_safe_asset_filename(&filename) {
            continue;
        }
        let version = extract_version_from_filename(&filename);
        out.push(Sha256Entry {
            sha256: hash,
            filename,
            version,
        });
    }
    out
}

/// 在解析后的 SHA256SUMS 列表中按文件名大小写不敏感查找目标哈希。
pub fn find_sha256_for_filename(entries: &[Sha256Entry], target_name: &str) -> Option<String> {
    let want = target_name.trim().to_lowercase();
    entries
        .iter()
        .find(|e| e.filename.to_lowercase() == want)
        .map(|e| e.sha256.clone())
}

/// 按当前运行形态（安装版 / 便携版）匹配最合适的 Release 资产。
pub fn match_release_asset(assets: &[ReleaseAsset], mode: InstallMode) -> Option<&ReleaseAsset> {
    match mode {
        InstallMode::Installed => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                is_safe_asset_filename(&a.name)
                    && n.ends_with(".exe")
                    && (n.contains("setup") || n.contains("x64"))
            })
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| is_safe_asset_filename(&a.name) && a.name.to_lowercase().ends_with(".exe"))
            }),
        InstallMode::Portable => assets
            .iter()
            .find(|a| {
                let n = a.name.to_lowercase();
                is_safe_asset_filename(&a.name) && n.ends_with(".zip") && n.contains("portable")
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let n = a.name.to_lowercase();
                    is_safe_asset_filename(&a.name) && n.ends_with(".zip") && !n.starts_with("code")
                })
            }),
    }
}

/// 在 SHA256SUMS 条目中按运行形态挑出匹配产物（供自定义静态目录更新源使用）。
pub fn pick_entry_for_mode(entries: &[Sha256Entry], mode: InstallMode) -> Option<&Sha256Entry> {
    match mode {
        InstallMode::Installed => entries
            .iter()
            .find(|e| {
                let n = e.filename.to_lowercase();
                n.ends_with(".exe") && (n.contains("setup") || n.contains("x64"))
            })
            .or_else(|| entries.iter().find(|e| e.filename.to_lowercase().ends_with(".exe"))),
        InstallMode::Portable => entries
            .iter()
            .find(|e| {
                let n = e.filename.to_lowercase();
                n.ends_with(".zip") && n.contains("portable")
            })
            .or_else(|| {
                entries.iter().find(|e| {
                    let n = e.filename.to_lowercase();
                    n.ends_with(".zip") && !n.starts_with("code")
                })
            }),
    }
}

/// 构造国内加速镜像 ↔ GitHub 原链双向自动回退候选列表。
/// 仅对 GitHub 链接叠加加速前缀；非 GitHub 链接（如本地回环或自定义国内源）原样返回。
pub fn build_download_candidates(raw_url: &str, prefer_mirror: bool) -> Vec<(String, String)> {
    let clean = raw_url.trim().to_string();
    let is_gh = clean.starts_with("https://github.com/")
        || clean.starts_with("https://objects.githubusercontent.com/")
        || clean.starts_with("https://raw.githubusercontent.com/");

    if !is_gh {
        return vec![("直连源".into(), clean)];
    }

    let mut mirrors: Vec<(String, String)> = MIRROR_PREFIXES
        .iter()
        .enumerate()
        .map(|(i, prefix)| {
            (
                format!("国内加速镜像{}", if i == 0 { "" } else { "（备用）" }),
                format!("{prefix}{clean}"),
            )
        })
        .collect();
    let direct = ("GitHub 原链".to_string(), clean);

    if prefer_mirror {
        mirrors.push(direct);
        mirrors
    } else {
        let mut out = vec![direct];
        out.extend(mirrors);
        out
    }
}

/// 强制完整性校验：核验文件头魔数（.exe 为 "MZ"，.zip 为 "PK"）+ 流式 SHA-256 逐字符比对。
pub fn verify_package_file(
    path: &Path,
    filename: &str,
    expected_sha256: &str,
) -> Result<String, String> {
    let expected = expected_sha256.trim().to_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("预期 SHA-256 摘要格式无效，已中止更新".into());
    }
    let meta = fs::metadata(path).map_err(|e| format!("无法读取已下载更新包：{e}"))?;
    if meta.len() < 32 {
        return Err("更新包体积异常偏小，疑似下载不完整".into());
    }

    let mut head = [0u8; 2];
    {
        let mut f = File::open(path).map_err(|e| format!("无法打开更新包：{e}"))?;
        f.read_exact(&mut head)
            .map_err(|e| format!("读取更新包文件头失败：{e}"))?;
    }
    let low = filename.to_lowercase();
    if low.ends_with(".exe") && &head != b"MZ" {
        return Err("文件头不是有效的 Windows 安装程序（疑似镜像返回错误网页）".into());
    }
    if low.ends_with(".zip") && &head != b"PK" {
        return Err("文件头不是有效的 ZIP 压缩包（疑似镜像返回错误网页）".into());
    }

    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(format!(
            "SHA-256 校验未通过（期望 {}…，实际 {}…），已自动删除临时文件",
            &expected[..12],
            &actual[..12]
        ));
    }
    Ok(actual)
}

// ============================================================
// 网络请求（双向镜像回退 + 全程 CREATE_NO_WINDOW）
// ============================================================

fn curl_get_text_single(url: &str, timeout_secs: u64) -> Result<String, String> {
    let clean = validate_update_url(url)?;
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-fsSL",
        "--max-time",
        &timeout_secs.to_string(),
        "-H",
        "User-Agent: local-ai-helper-tauri",
    ]);
    if !is_loopback_http(&clean) {
        cmd.args(["--proto", "=https"]);
    }
    cmd.arg(&clean);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().map_err(|e| format!("调用 curl.exe 失败：{e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "网络请求失败".into()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn fetch_text_with_fallback(raw_url: &str, prefer_mirror: bool, timeout_secs: u64) -> Result<(String, String), String> {
    let candidates = build_download_candidates(raw_url, prefer_mirror);
    let mut last_err = String::from("所有候选更新通道均不可达");
    for (label, url) in candidates {
        match curl_get_text_single(&url, timeout_secs) {
            Ok(body) if !body.trim().is_empty() => return Ok((label, body)),
            Ok(_) => last_err = format!("{label}返回空响应"),
            Err(e) => last_err = format!("{label}失败：{e}"),
        }
    }
    Err(last_err)
}

fn curl_head_content_length(url: &str, timeout_secs: u64) -> u64 {
    let Ok(clean) = validate_update_url(url) else {
        return 0;
    };
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-sSLI",
        "--max-time",
        &timeout_secs.to_string(),
        "-H",
        "User-Agent: local-ai-helper-tauri",
    ]);
    if !is_loopback_http(&clean) {
        cmd.args(["--proto", "=https"]);
    }
    cmd.arg(&clean);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else { return 0 };
    if !out.status.success() {
        return 0;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut size = 0u64;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(n) = v.trim().parse::<u64>() {
                    if n > 0 {
                        size = n;
                    }
                }
            }
        }
    }
    size
}

/// 从指定静态目录根地址（含 SHA256SUMS.txt）检查更新（供自定义源与本地回环 E2E 测试）。
pub fn check_update_from_base_url(
    current: &str,
    base_url: &str,
    mode: InstallMode,
    source_label: &str,
) -> Result<serde_json::Value, String> {
    let clean_base = validate_update_url(base_url)?;
    let sums_url = format!("{clean_base}/SHA256SUMS.txt");
    let raw = curl_get_text_single(&sums_url, 6)?;
    let entries = parse_sha256sums(&raw);
    let Some(entry) = pick_entry_for_mode(&entries, mode) else {
        return Err(format!(
            "更新源的 SHA256SUMS.txt 中未找到匹配当前形态（{}）的更新包",
            mode.label()
        ));
    };
    let latest_ver = entry
        .version
        .clone()
        .ok_or_else(|| "无法从更新包文件名解析最新版本号".to_string())?;
    let has_update = is_newer_semver(current, &latest_ver);
    let download_url = format!("{clean_base}/{}", entry.filename);
    let total_bytes = if has_update {
        curl_head_content_length(&download_url, 4)
    } else {
        0
    };

    Ok(json!({
        "ok": true,
        "currentVersion": current,
        "installMode": mode,
        "installModeLabel": mode.label(),
        "latestVersion": latest_ver,
        "latestTag": format!("v{latest_ver}"),
        "title": format!("本地 AI 助手 v{latest_ver}"),
        "releaseNotes": "",
        "hasUpdate": has_update,
        "canInAppUpdate": has_update,
        "sourceLabel": source_label,
        "downloadUrl": download_url,
        "sumsUrl": sums_url,
        "filename": entry.filename,
        "sha256": entry.sha256,
        "totalBytes": total_bytes,
        "releaseUrl": GITHUB_RELEASES_URL,
        "lanzouUrl": LANZOU_URL,
        "lanzouCode": LANZOU_CODE,
        "summary": if has_update {
            format!(
                "发现新版本 v{}（当前 v{} · {}），支持软件内下载并强制核验 SHA-256 后自动升级。",
                latest_ver, current, mode.label()
            )
        } else {
            format!("当前已是最新版本（v{} · {}）。", current, mode.label())
        }
    }))
}

/// 检查更新主入口：
/// 1) 若配置了自定义更新源，优先读其 SHA256SUMS.txt；
/// 2) 默认零配置请求 GitHub Releases latest API，按运行形态自动匹配安装版/便携版资产与 SHA256SUMS.txt；
/// 3) 失败温和降级至蓝奏云永久链接，绝不报错打断。
pub fn check_app_update(current: &str) -> serde_json::Value {
    let cfg = load_config();
    let mode = current_install_mode();

    if !cfg.custom_base_url.trim().is_empty() {
        let label = if is_loopback_http(&cfg.custom_base_url) {
            "本机测试更新源"
        } else {
            "自定义更新源"
        };
        if let Ok(res) = check_update_from_base_url(current, &cfg.custom_base_url, mode, label) {
            return res;
        }
    }

    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-fsSL",
        "--proto",
        "=https",
        "--max-time",
        "8",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "User-Agent: local-ai-helper-tauri",
        GITHUB_API_LATEST,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    match cmd.output() {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                let tag = v
                    .get("tag_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let latest_ver = tag.trim_start_matches(['v', 'V']).to_string();
                let title = v
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let body_notes = v
                    .get("body")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .take(1200)
                    .collect::<String>();
                let html_url = v
                    .get("html_url")
                    .and_then(|x| x.as_str())
                    .unwrap_or(GITHUB_RELEASES_URL)
                    .to_string();
                let has_update = is_newer_semver(current, &tag);

                let raw_assets: Vec<ReleaseAsset> = v
                    .get("assets")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| {
                                Some(ReleaseAsset {
                                    name: a.get("name")?.as_str()?.trim().to_string(),
                                    download_url: a
                                        .get("browser_download_url")?
                                        .as_str()?
                                        .trim()
                                        .to_string(),
                                    size: a.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                let matched_asset = match_release_asset(&raw_assets, mode);
                let sums_asset = raw_assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

                let mut expected_sha = String::new();
                if has_update {
                    if let (Some(asset), Some(sums)) = (matched_asset, sums_asset) {
                        if let Ok((_chan, raw_sums)) =
                            fetch_text_with_fallback(&sums.download_url, cfg.prefer_mirror, 8)
                        {
                            let parsed = parse_sha256sums(&raw_sums);
                            if let Some(h) = find_sha256_for_filename(&parsed, &asset.name) {
                                expected_sha = h;
                            }
                        }
                    }
                }

                let can_in_app = has_update && matched_asset.is_some() && sums_asset.is_some();
                return json!({
                    "ok": true,
                    "currentVersion": current,
                    "installMode": mode,
                    "installModeLabel": mode.label(),
                    "latestVersion": latest_ver,
                    "latestTag": tag,
                    "title": title,
                    "releaseNotes": body_notes,
                    "hasUpdate": has_update,
                    "canInAppUpdate": can_in_app,
                    "sourceLabel": if cfg.prefer_mirror { "GitHub Releases（优先国内加速镜像）" } else { "GitHub Releases（直连优先）" },
                    "downloadUrl": matched_asset.map(|a| a.download_url.clone()),
                    "sumsUrl": sums_asset.map(|a| a.download_url.clone()),
                    "filename": matched_asset.map(|a| a.name.clone()),
                    "sha256": if expected_sha.is_empty() { None } else { Some(expected_sha) },
                    "totalBytes": matched_asset.map(|a| a.size).unwrap_or(0),
                    "releaseUrl": html_url,
                    "lanzouUrl": LANZOU_URL,
                    "lanzouCode": LANZOU_CODE,
                    "summary": if has_update {
                        if can_in_app {
                            format!(
                                "发现新版本 {}（当前 v{} · {}），可点「立即下载并更新」（自动核验 SHA-256），或从蓝奏云手动下载。",
                                tag, current, mode.label()
                            )
                        } else {
                            format!(
                                "发现新版本 {}（当前 v{} · {}），该发行版暂未附带对应形态校验包，建议从蓝奏云或 GitHub 手动下载。",
                                tag, current, mode.label()
                            )
                        }
                    } else {
                        format!("当前已是最新版本（v{} · {}）。", current, mode.label())
                    }
                });
            }
            json!({
                "ok": false,
                "currentVersion": current,
                "installMode": mode,
                "installModeLabel": mode.label(),
                "hasUpdate": false,
                "canInAppUpdate": false,
                "releaseUrl": GITHUB_RELEASES_URL,
                "lanzouUrl": LANZOU_URL,
                "lanzouCode": LANZOU_CODE,
                "summary": "更新信息解析失败，可直接点下方蓝奏云永久直链或 GitHub 页面查看最新版。"
            })
        }
        _ => json!({
            "ok": false,
            "currentVersion": current,
            "installMode": mode,
            "installModeLabel": mode.label(),
            "hasUpdate": false,
            "canInAppUpdate": false,
            "releaseUrl": GITHUB_RELEASES_URL,
            "lanzouUrl": LANZOU_URL,
            "lanzouCode": LANZOU_CODE,
            "summary": "当前网络暂时连不上 GitHub Releases，可直接点下方蓝奏云永久直链（提取码 11）下载最新版。"
        }),
    }
}

// ============================================================
// 流式下载（双向镜像回退）+ 强制 SHA-256 校验 + 双形态无黑框升级重启
// ============================================================

fn update_cache_dir() -> PathBuf {
    std::env::temp_dir().join("local-ai-helper-update")
}

/// 阻塞式流式下载与校验核心（支持镜像 ↔ 原链自动回退；既供后台线程调用，也直接供本地 HTTP Mock 集成测试调用）。
pub fn download_and_verify_blocking<F>(
    dest_dir: &Path,
    download_url: &str,
    sums_url: Option<&str>,
    filename: &str,
    expected_sha256_opt: Option<&str>,
    total_bytes: u64,
    prefer_mirror: bool,
    cancel_flag: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(&str, u64, u64, f64, f64, &str),
{
    let _ = validate_update_url(download_url)?;
    if !is_safe_asset_filename(filename) {
        return Err("更新包文件名不合法（含路径穿越或非法扩展名），已拒绝下载".into());
    }

    // 1. 强制获取预期 SHA-256（若未预先拿到，必须先下载 SHA256SUMS.txt 解析；找不到直接中止）
    let expected_sha256 = if let Some(h) = expected_sha256_opt.filter(|s| s.trim().len() == 64) {
        h.trim().to_lowercase()
    } else if let Some(su) = sums_url.filter(|s| !s.trim().is_empty()) {
        on_progress("checking", 0, total_bytes, 0.0, 0.0, "正在下载 SHA256SUMS.txt 校验清单…");
        let (_chan, raw_sums) = fetch_text_with_fallback(su, prefer_mirror, 10)
            .map_err(|e| format!("拉取 SHA256SUMS.txt 失败：{e}"))?;
        let parsed = parse_sha256sums(&raw_sums);
        find_sha256_for_filename(&parsed, filename).ok_or_else(|| {
            format!("SHA256SUMS.txt 中未找到 {filename} 的校验项，已安全中止更新")
        })?
    } else {
        return Err("缺少 SHA256SUMS.txt 校验信息，已安全中止更新".into());
    };

    fs::create_dir_all(dest_dir).map_err(|e| format!("创建临时更新目录失败：{e}"))?;
    let final_path = dest_dir.join(filename);
    let part_path = dest_dir.join(format!("{filename}.part"));
    let _ = fs::remove_file(&part_path);
    let _ = fs::remove_file(&final_path);

    // 2. 双向镜像/原链回退流式下载
    let candidates = build_download_candidates(download_url, prefer_mirror);
    let mut downloaded_ok = false;
    let mut last_dl_err = String::from("更新包下载失败");

    for (chan_label, cand_url) in candidates {
        if cancel_flag.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&part_path);
            return Err("已取消下载".into());
        }
        let Ok(clean_url) = validate_update_url(&cand_url) else {
            continue;
        };
        let _ = fs::remove_file(&part_path);
        on_progress(
            "downloading",
            0,
            total_bytes,
            0.0,
            0.0,
            &format!("正在通过{chan_label}下载 {filename}…"),
        );

        let mut cmd = Command::new("curl.exe");
        cmd.args(["-sS", "-L", "--fail", "--connect-timeout", "15", "-o"])
            .arg(&part_path);
        if !is_loopback_http(&clean_url) {
            cmd.args(["--proto", "=https"]);
        }
        cmd.arg(&clean_url)
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                last_dl_err = format!("无法启动系统下载工具 curl.exe：{e}");
                continue;
            }
        };

        let mut last_bytes = 0u64;
        let mut last_tick = Instant::now();

        let status_res = loop {
            if cancel_flag.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&part_path);
                return Err("已取消下载".into());
            }
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) => {
                    thread::sleep(Duration::from_millis(200));
                    let cur = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                    let dt = last_tick.elapsed().as_secs_f64().max(0.05);
                    let speed = cur.saturating_sub(last_bytes) as f64 / dt;
                    let pct = if total_bytes > 0 {
                        ((cur as f64 / total_bytes as f64) * 100.0).min(99.5)
                    } else {
                        0.0
                    };
                    on_progress(
                        "downloading",
                        cur,
                        total_bytes,
                        speed,
                        pct,
                        &format!("正在通过{chan_label}下载…"),
                    );
                    last_bytes = cur;
                    last_tick = Instant::now();
                }
                Err(e) => {
                    let _ = child.kill();
                    break Err(format!("监测下载进程异常：{e}"));
                }
            }
        };

        match status_res {
            Ok(st) if st.success() => {
                downloaded_ok = true;
                break;
            }
            Ok(_) => {
                let mut err_buf = String::new();
                if let Some(mut se) = child.stderr.take() {
                    let _ = se.read_to_string(&mut err_buf);
                }
                let _ = fs::remove_file(&part_path);
                last_dl_err = format!(
                    "{chan_label}下载失败：{}",
                    if err_buf.trim().is_empty() {
                        "连接中断或超时"
                    } else {
                        err_buf.trim()
                    }
                );
            }
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                last_dl_err = e;
            }
        }
    }

    if !downloaded_ok {
        let _ = fs::remove_file(&part_path);
        return Err(format!("{last_dl_err}（可改用下方蓝奏云手动下载）"));
    }

    // 3. 强制魔数 + 流式 SHA-256 校验；失败立即删除临时文件并中止
    let cur_len = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(total_bytes);
    on_progress(
        "verifying",
        cur_len,
        cur_len.max(total_bytes),
        0.0,
        99.8,
        "下载完成，正在核验 SHA-256 完整性…",
    );

    let verified_hash = match verify_package_file(&part_path, filename, &expected_sha256) {
        Ok(h) => h,
        Err(e) => {
            let _ = fs::remove_file(&part_path);
            return Err(e);
        }
    };

    fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        format!("保存已校验更新包失败：{e}")
    })?;

    let final_len = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(total_bytes);
    on_progress(
        "verifying",
        final_len,
        final_len.max(total_bytes),
        0.0,
        100.0,
        "SHA-256 校验通过",
    );

    Ok((final_path, verified_hash))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadInput {
    pub version: String,
    pub download_url: String,
    #[serde(default)]
    pub sums_url: Option<String>,
    pub filename: String,
    #[serde(default)]
    pub expected_sha256: String,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub install_mode: Option<InstallMode>,
    /// 若为 true：下载并 SHA-256 校验通过后自动执行对应形态的静默更新并重启；
    /// 否则进入 ready 态等待手动点击「立即安装并重启」。
    #[serde(default)]
    pub auto_apply: bool,
}

pub fn start_download(app: AppHandle, input: UpdateDownloadInput) -> Result<String, String> {
    let _ = validate_update_url(&input.download_url)?;
    if !is_safe_asset_filename(&input.filename) {
        return Err("更新包文件名不合法".into());
    }
    let cancel_flag = {
        let mut slot = active_cancel_slot().lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err("已有更新包正在下载中".into());
        }
        let f = Arc::new(AtomicBool::new(false));
        *slot = Some(f.clone());
        f
    };

    {
        let mut ready = ready_package_slot().lock().unwrap_or_else(|e| e.into_inner());
        *ready = None;
    }

    let cfg = load_config();
    let mode = input.install_mode.unwrap_or_else(current_install_mode);
    let fname_msg = input.filename.clone();

    let _ = app.emit(
        "app-update-progress",
        json!({
            "status": "downloading",
            "version": input.version,
            "downloadedBytes": 0,
            "totalBytes": input.total_bytes,
            "speedBps": 0,
            "percent": 0.0,
            "message": "正在准备下载通道…",
        }),
    );

    thread::spawn(move || {
        let dest_dir = update_cache_dir();
        let app_emit = app.clone();
        let ver_emit = input.version.clone();
        let exp_opt = if input.expected_sha256.trim().is_empty() {
            None
        } else {
            Some(input.expected_sha256.as_str())
        };

        let res = download_and_verify_blocking(
            &dest_dir,
            &input.download_url,
            input.sums_url.as_deref(),
            &input.filename,
            exp_opt,
            input.total_bytes,
            cfg.prefer_mirror,
            cancel_flag.clone(),
            |stage, cur, tot, speed, pct, msg| {
                let _ = app_emit.emit(
                    "app-update-progress",
                    json!({
                        "status": stage,
                        "version": ver_emit,
                        "downloadedBytes": cur,
                        "totalBytes": tot,
                        "speedBps": speed.round() as u64,
                        "percent": (pct * 10.0).round() / 10.0,
                        "message": msg,
                    }),
                );
            },
        );

        {
            let mut slot = active_cancel_slot().lock().unwrap_or_else(|e| e.into_inner());
            *slot = None;
        }

        match res {
            Ok((path, hash)) => {
                {
                    let mut ready = ready_package_slot().lock().unwrap_or_else(|e| e.into_inner());
                    *ready = Some(ReadyPackage {
                        path: path.clone(),
                        expected_sha256: hash.clone(),
                        version: input.version.clone(),
                        mode,
                    });
                }
                let _ = app.emit(
                    "app-update-progress",
                    json!({
                        "status": "ready",
                        "version": input.version,
                        "percent": 100.0,
                        "sha256": hash,
                        "installMode": mode,
                        "filePath": path.display().to_string(),
                        "message": "SHA-256 校验通过",
                    }),
                );

                if input.auto_apply {
                    let _ = app.emit(
                        "app-update-progress",
                        json!({
                            "status": "applying",
                            "version": input.version,
                            "percent": 100.0,
                            "sha256": hash,
                            "message": format!("正在以{}方式后台静默更新并重启…", mode.label()),
                        }),
                    );
                    if let Err(e) = launch_verified_installer(app.clone()) {
                        let _ = app.emit(
                            "app-update-progress",
                            json!({
                                "status": "error",
                                "version": input.version,
                                "error": e,
                            }),
                        );
                    }
                }
            }
            Err(err) => {
                let is_cancel = cancel_flag.load(Ordering::Relaxed);
                let _ = app.emit(
                    "app-update-progress",
                    json!({
                        "status": if is_cancel { "cancelled" } else { "error" },
                        "version": input.version,
                        "error": err,
                    }),
                );
            }
        }
    });

    Ok(format!("开始下载更新包 {fname_msg}"))
}

pub fn cancel_download() -> bool {
    let slot = active_cancel_slot().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(flag) = slot.as_ref() {
        flag.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

/// 在临时目录解压便携版 ZIP 并递归寻找/核验主程序 local-ai-helper.exe 是否存在。
fn extract_and_verify_portable_zip(zip_path: &Path, staging_dir: &Path, exe_name: &str) -> Result<PathBuf, String> {
    let _ = fs::remove_dir_all(staging_dir);
    fs::create_dir_all(staging_dir).map_err(|e| format!("创建便携版解压目录失败：{e}"))?;

    let script = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        ps_escape(&zip_path.display().to_string()),
        ps_escape(&staging_dir.display().to_string())
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &script,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("解压便携版更新包失败：{e}"))?;
    if !out.status.success() {
        let _ = fs::remove_dir_all(staging_dir);
        return Err(format!(
            "解压便携版更新包失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }

    // 检查根层或单层子目录中是否存在主程序 .exe
    let direct = staging_dir.join(exe_name);
    if direct.is_file() {
        return Ok(staging_dir.to_path_buf());
    }
    if let Ok(entries) = fs::read_dir(staging_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && p.join(exe_name).is_file() {
                return Ok(p);
            }
        }
    }
    let _ = fs::remove_dir_all(staging_dir);
    Err(format!("便携版压缩包解压后未找到主程序 {exe_name}，已中止更新"))
}

/// 二次复核已就绪更新包 SHA-256 → 停托管 llama-server → 无黑框后台脚本等待退出、覆盖并自动重启。
pub fn launch_verified_installer(app: AppHandle) -> Result<String, String> {
    let item = {
        let ready = ready_package_slot().lock().unwrap_or_else(|e| e.into_inner());
        ready.clone()
    }
    .ok_or_else(|| "尚未完成更新包下载与校验，请先下载更新".to_string())?;

    let fname = item
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("update.exe");
    verify_package_file(&item.path, fname, &item.expected_sha256)?;

    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
    let current_dir = current_exe
        .parent()
        .ok_or_else(|| "无法获取当前程序目录".to_string())?
        .to_path_buf();
    let exe_name = current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("local-ai-helper.exe")
        .to_string();
    let current_pid = std::process::id();

    let script_path = update_cache_dir().join(format!("apply_update_{current_pid}.ps1"));
    let script_body = match item.mode {
        InstallMode::Installed => {
            format!(
                "$ErrorActionPreference = 'SilentlyContinue'\r\n\
                 $pidToWait = {current_pid}\r\n\
                 for ($i = 0; $i -lt 120; $i++) {{\r\n\
                     if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}\r\n\
                     Start-Sleep -Milliseconds 250\r\n\
                 }}\r\n\
                 $proc = Start-Process -FilePath '{installer}' -ArgumentList '/S' -Wait -PassThru -WindowStyle Hidden\r\n\
                 Start-Sleep -Milliseconds 600\r\n\
                 if (Test-Path -LiteralPath '{restart_exe}') {{\r\n\
                     Start-Process -FilePath '{restart_exe}'\r\n\
                 }}\r\n\
                 Remove-Item -LiteralPath '{installer}' -Force -ErrorAction SilentlyContinue\r\n\
                 Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\r\n",
                installer = ps_escape(&item.path.display().to_string()),
                restart_exe = ps_escape(&current_exe.display().to_string()),
            )
        }
        InstallMode::Portable => {
            let staging_root = update_cache_dir().join(format!("portable_staging_{current_pid}"));
            let source_root = extract_and_verify_portable_zip(&item.path, &staging_root, &exe_name)?;
            format!(
                "$ErrorActionPreference = 'SilentlyContinue'\r\n\
                 $pidToWait = {current_pid}\r\n\
                 for ($i = 0; $i -lt 120; $i++) {{\r\n\
                     if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}\r\n\
                     Start-Sleep -Milliseconds 250\r\n\
                 }}\r\n\
                 Copy-Item -Path (Join-Path '{src_dir}' '*') -Destination '{dst_dir}' -Recurse -Force\r\n\
                 Start-Sleep -Milliseconds 400\r\n\
                 if (Test-Path -LiteralPath '{restart_exe}') {{\r\n\
                     Start-Process -FilePath '{restart_exe}'\r\n\
                 }}\r\n\
                 Remove-Item -LiteralPath '{staging_root}' -Recurse -Force -ErrorAction SilentlyContinue\r\n\
                 Remove-Item -LiteralPath '{zip_file}' -Force -ErrorAction SilentlyContinue\r\n\
                 Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\r\n",
                src_dir = ps_escape(&source_root.display().to_string()),
                dst_dir = ps_escape(&current_dir.display().to_string()),
                restart_exe = ps_escape(&current_exe.display().to_string()),
                staging_root = ps_escape(&staging_root.display().to_string()),
                zip_file = ps_escape(&item.path.display().to_string()),
            )
        }
    };

    fs::write(&script_path, script_body.as_bytes())
        .map_err(|e| format!("写入后台更新脚本失败：{e}"))?;

    // 先停止托管的 llama-server.exe 释放 DLL 文件锁
    crate::runtime::stop();

    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&script_path)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.spawn()
        .map_err(|e| format!("启动无黑框后台更新脚本失败：{e}"))?;

    let app_exit = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        app_exit.exit(0);
    });

    Ok(format!(
        "已启动 v{} {}后台静默升级，软件即将自动退出并重启为新版本。",
        item.version,
        item.mode.label()
    ))
}

// ============================================================
// 单元测试与本地回环 HTTP Mock 全链路测试
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn semver版本号比对覆盖v前缀多位数与预发布后缀() {
        assert!(is_newer_semver("1.0.0", "v1.0.1"));
        assert!(is_newer_semver("1.2.0", "v1.10.0"));
        assert!(is_newer_semver("0.9.9", "v1.0.0"));
        assert!(is_newer_semver("1.0.0", "v2.0.0-rc.1"));
        assert!(!is_newer_semver("1.10.0", "v1.2.0"));
        assert!(!is_newer_semver("1.0.0", "v1.0.0"));
        assert!(!is_newer_semver("1.0.0", "v1.0.0-beta.1"));
        assert!(!is_newer_semver("1.0.0", "invalid"));
    }

    #[test]
    fn 纯rust_sha256符合nist标准向量() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_bytes(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn 解析sha256sums兼容utf8_bom多空格星号大小写并拦路径穿越() {
        let h1 = "D5E4167EE2719115A4048F7492AFE8FC74A0B278A4EDEC412337A705A5557F50";
        let h2 = "8b6588503e5d685f73191cb31e3d7c7860da74b653339a03f4641909a73d8ab7";
        let raw = format!(
            "\u{feff}# release checksums\r\n\
             {h1}    LocalAIHelper_1.1.0_x64-setup.exe\r\n\
             {h2} *LocalAIHelper_1.1.0_windows_x64_portable.zip\r\n\
             {h1}  ../evil_1.2.0.exe\r\n\
             badhash  LocalAIHelper_1.3.0_x64-setup.exe\r\n"
        );
        let parsed = parse_sha256sums(&raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            find_sha256_for_filename(&parsed, "localaihelper_1.1.0_x64-setup.exe").as_deref(),
            Some("d5e4167ee2719115a4048f7492afe8fc74a0b278a4edec412337a705a5557f50")
        );
        assert_eq!(
            find_sha256_for_filename(&parsed, "LOCALAIHELPER_1.1.0_WINDOWS_X64_PORTABLE.ZIP")
                .as_deref(),
            Some(h2)
        );
        assert!(parse_sha256sums("").is_empty());
    }

    #[test]
    fn 运行形态识别与安装版便携版资产匹配准确() {
        // 1) AppData\Local / Program Files 识别为安装版
        assert_eq!(
            detect_install_mode(Path::new(
                r"C:\Users\Demo\AppData\Local\本地AI助手\local-ai-helper.exe"
            )),
            InstallMode::Installed
        );
        assert_eq!(
            detect_install_mode(Path::new(
                r"C:\Program Files\LocalAIHelper\local-ai-helper.exe"
            )),
            InstallMode::Installed
        );

        // 2) 同目录有 uninstall.exe 识别为安装版
        let tmp_inst = std::env::temp_dir().join(format!("lah_mode_inst_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_inst);
        fs::create_dir_all(&tmp_inst).unwrap();
        fs::write(tmp_inst.join("uninstall.exe"), b"MZ").unwrap();
        assert_eq!(
            detect_install_mode(&tmp_inst.join("local-ai-helper.exe")),
            InstallMode::Installed
        );
        let _ = fs::remove_dir_all(&tmp_inst);

        // 3) 独立便携目录识别为便携版
        assert_eq!(
            detect_install_mode(Path::new(r"D:\PortableApps\LocalAIHelper\local-ai-helper.exe")),
            InstallMode::Portable
        );

        // 4) Release 资产按形态精准匹配
        let assets = vec![
            ReleaseAsset {
                name: "code.zip".into(),
                download_url: "https://github.com/SparkforDream/local-ai-helper-tauri/releases/download/v1.1.0/code.zip".into(),
                size: 1000,
            },
            ReleaseAsset {
                name: "LocalAIHelper_1.1.0_x64-setup.exe".into(),
                download_url: "https://github.com/SparkforDream/local-ai-helper-tauri/releases/download/v1.1.0/LocalAIHelper_1.1.0_x64-setup.exe".into(),
                size: 16_000_000,
            },
            ReleaseAsset {
                name: "LocalAIHelper_1.1.0_windows_x64_portable.zip".into(),
                download_url: "https://github.com/SparkforDream/local-ai-helper-tauri/releases/download/v1.1.0/LocalAIHelper_1.1.0_windows_x64_portable.zip".into(),
                size: 18_000_000,
            },
            ReleaseAsset {
                name: "SHA256SUMS.txt".into(),
                download_url: "https://github.com/SparkforDream/local-ai-helper-tauri/releases/download/v1.1.0/SHA256SUMS.txt".into(),
                size: 256,
            },
        ];
        assert_eq!(
            match_release_asset(&assets, InstallMode::Installed).unwrap().name,
            "LocalAIHelper_1.1.0_x64-setup.exe"
        );
        assert_eq!(
            match_release_asset(&assets, InstallMode::Portable).unwrap().name,
            "LocalAIHelper_1.1.0_windows_x64_portable.zip"
        );
    }

    #[test]
    fn 国内加速镜像与github原链双向回退顺序正确() {
        let gh = "https://github.com/SparkforDream/local-ai-helper-tauri/releases/download/v1.0.1/LocalAIHelper_1.0.1_x64-setup.exe";
        let mirror_first = build_download_candidates(gh, true);
        assert!(mirror_first[0].1.starts_with("https://gh-proxy.com/"));
        assert_eq!(mirror_first.last().unwrap().1, gh);

        let direct_first = build_download_candidates(gh, false);
        assert_eq!(direct_first[0].1, gh);
        assert!(direct_first[1].1.starts_with("https://gh-proxy.com/"));

        assert!(validate_update_url("http://public.example.com/latest").is_err());
        assert!(validate_update_url("http://127.0.0.1:18999/latest").is_ok());
    }

    fn spawn_local_update_server(files: Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for _ in 0..10 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let map = files.clone();
                thread::spawn(move || {
                    let mut reader = BufReader::new(&stream);
                    let mut req_line = String::new();
                    let _ = reader.read_line(&mut req_line);
                    let parts: Vec<&str> = req_line.split_whitespace().collect();
                    let method = parts.first().copied().unwrap_or("GET");
                    let path = parts.get(1).copied().unwrap_or("/");
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                            break;
                        }
                    }
                    if let Some((_, payload)) = map.iter().find(|(p, _)| p == path) {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            payload.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        if method != "HEAD" {
                            let _ = stream.write_all(payload);
                        }
                    } else {
                        let body = b"<html>404 Not Found</html>";
                        let header = format!(
                            "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        if method != "HEAD" {
                            let _ = stream.write_all(body);
                        }
                    }
                    let _ = stream.flush();
                });
            }
        });
        format!("http://127.0.0.1:{}/latest", addr.port())
    }

    #[test]
    fn 本地http更新源端到端直读下载进度回调与sha256校验全闭环() {
        let mut fake_exe = Vec::with_capacity(8192);
        fake_exe.extend_from_slice(b"MZ\x90\x00LOCAL_AI_HELPER_TEST_INSTALLER_PAYLOAD");
        fake_exe.resize(8192, 0x41);
        let exe_sha = sha256_bytes(&fake_exe);
        let exe_name = "LocalAIHelper_1.1.0_x64-setup.exe".to_string();

        let mut fake_zip = Vec::with_capacity(4096);
        fake_zip.extend_from_slice(b"PK\x03\x04LOCAL_AI_HELPER_PORTABLE_ZIP_PAYLOAD");
        fake_zip.resize(4096, 0x55);
        let zip_sha = sha256_bytes(&fake_zip);
        let zip_name = "LocalAIHelper_1.1.0_windows_x64_portable.zip".to_string();

        // 带 UTF-8 BOM 的标准校验清单
        let sums = format!("\u{feff}{exe_sha}  {exe_name}\n{zip_sha} *{zip_name}\n");
        let base_url = spawn_local_update_server(vec![
            ("/latest/SHA256SUMS.txt".into(), sums.into_bytes()),
            (format!("/latest/{exe_name}"), fake_exe),
            (format!("/latest/{zip_name}"), fake_zip),
        ]);

        // 1. 安装版检查与全链路下载校验（通过 sums_url 动态拉取解析 SHA256SUMS.txt）
        let check = check_update_from_base_url("1.0.0", &base_url, InstallMode::Installed, "本机测试源")
            .unwrap();
        assert_eq!(check["hasUpdate"], true);
        assert_eq!(check["latestVersion"], "1.1.0");
        assert_eq!(check["installMode"], "installed");

        let tmp_dir = std::env::temp_dir().join(format!("lah_upd_e2e_ok_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let mut stages = Vec::new();
        let (saved_path, got_hash) = download_and_verify_blocking(
            &tmp_dir,
            check["downloadUrl"].as_str().unwrap(),
            check["sumsUrl"].as_str(),
            &exe_name,
            None,
            check["totalBytes"].as_u64().unwrap_or(0),
            true,
            Arc::new(AtomicBool::new(false)),
            |stage, _, _, _, _, _| stages.push(stage.to_string()),
        )
        .unwrap();

        assert!(saved_path.is_file());
        assert_eq!(got_hash, exe_sha);
        assert!(stages.iter().any(|s| s == "checking"));
        assert!(stages.iter().any(|s| s == "downloading"));
        assert!(stages.iter().any(|s| s == "verifying"));

        // 2. 便携版检查与校验通过
        let check_p = check_update_from_base_url("1.0.0", &base_url, InstallMode::Portable, "本机测试源")
            .unwrap();
        assert_eq!(check_p["filename"], zip_name);
        let (saved_zip, got_zip_hash) = download_and_verify_blocking(
            &tmp_dir,
            check_p["downloadUrl"].as_str().unwrap(),
            check_p["sumsUrl"].as_str(),
            &zip_name,
            None,
            4096,
            false,
            Arc::new(AtomicBool::new(false)),
            |_, _, _, _, _, _| {},
        )
        .unwrap();
        assert!(saved_zip.is_file());
        assert_eq!(got_zip_hash, zip_sha);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn 本地http更新源篡改包缺校验项与html伪装页均拦截并自动删临时文件() {
        let mut tampered = vec![0x42u8; 4096];
        tampered[0] = b'M';
        tampered[1] = b'Z';
        let expected_sha = sha256_bytes(b"MZ_ORIGINAL_GOOD_BINARY_CONTENT");
        let exe_name = "LocalAIHelper_1.2.0_x64-setup.exe".to_string();
        let html_fake = b"<html><body>404 page pretending to be exe payload padding 1234567890</body></html>".to_vec();
        let html_sha = sha256_bytes(&html_fake);
        let html_name = "LocalAIHelper_1.2.1_x64-setup.exe".to_string();

        let sums = format!("{expected_sha}  {exe_name}\n{html_sha}  {html_name}\n");
        let base_url = spawn_local_update_server(vec![
            ("/latest/SHA256SUMS.txt".into(), sums.into_bytes()),
            (format!("/latest/{exe_name}"), tampered),
            (format!("/latest/{html_name}"), html_fake),
        ]);

        let tmp_dir = std::env::temp_dir().join(format!("lah_upd_e2e_bad_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);

        // A. 篡改包拦截 + 删除临时文件
        let err = download_and_verify_blocking(
            &tmp_dir,
            &format!("{base_url}/{exe_name}"),
            Some(&format!("{base_url}/SHA256SUMS.txt")),
            &exe_name,
            None,
            4096,
            true,
            Arc::new(AtomicBool::new(false)),
            |_, _, _, _, _, _| {},
        )
        .unwrap_err();
        assert!(err.contains("SHA-256"), "预期报 SHA-256 错误，实际：{err}");
        assert!(!tmp_dir.join(&exe_name).exists());
        assert!(!tmp_dir.join(format!("{exe_name}.part")).exists());

        // B. HTML 伪装页拦截 + 删除临时文件
        let err_html = download_and_verify_blocking(
            &tmp_dir,
            &format!("{base_url}/{html_name}"),
            Some(&format!("{base_url}/SHA256SUMS.txt")),
            &html_name,
            None,
            80,
            true,
            Arc::new(AtomicBool::new(false)),
            |_, _, _, _, _, _| {},
        )
        .unwrap_err();
        assert!(err_html.contains("文件头"), "预期拦截非 MZ 文件头，实际：{err_html}");
        assert!(!tmp_dir.join(format!("{html_name}.part")).exists());

        // C. SHA256SUMS.txt 中找不到校验项直接中止
        let err_missing = download_and_verify_blocking(
            &tmp_dir,
            &format!("{base_url}/LocalAIHelper_9.9.9_x64-setup.exe"),
            Some(&format!("{base_url}/SHA256SUMS.txt")),
            "LocalAIHelper_9.9.9_x64-setup.exe",
            None,
            4096,
            true,
            Arc::new(AtomicBool::new(false)),
            |_, _, _, _, _, _| {},
        )
        .unwrap_err();
        assert!(err_missing.contains("未找到"), "预期拦截缺失校验项，实际：{err_missing}");

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
