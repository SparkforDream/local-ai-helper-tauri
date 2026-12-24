// ============================================================
// capability/recipe.rs —— 四步公式执行器
//
// 参照 Alpha 的做法：把「装一个软件」拆成固定流程，
// 每一步都是代码控制，模型只负责说话，不参与判断。
//
// 四步公式（用户要的就是这个最小闭环）：
//   ① 下载安装包
//   ② 校验安装包
//   ③ 运行安装包
//   ④ 核对装完的结果
//
// 设计纪律：
//   1. 每一步都能单独验证成败，失败立即停，不往下走。
//   2. 不可逆的动作（③）必须用户确认。
//   3. 所有路径来自本文件，不接受外部拼装。
// ============================================================

use super::{Args, Capability, Param, ParamType, Risk};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ─────────────────────────────────────────── recipe 定义

/// 一个软件的四步配方。
///
/// 只实现 Serialize：配方是编译期常量表，不从外部反序列化。
/// （`&'static [&'static str]` 无法实现 Deserialize，也不需要。）
#[derive(Debug, Clone, Serialize)]
pub struct Recipe {
    pub id: &'static str,
    pub name: &'static str,
    /// 安装包下载地址（只能是 https）
    pub url: &'static str,
    /// 下载后的文件名
    pub filename: &'static str,
    /// 期望的文件大小（字节）。用来在下载后判断是否完整。
    /// 官方不公示哈希，所以用「大小 + 数字签名」双重校验。
    pub size: u64,
    /// 滚动更新类官网直链（如火绒自动跳转最新版）的合法体积区间 `(min, max)`。
    /// 为 `Some` 时按区间 + 强制 `Valid` 数字签名校验；为 `None` 时精确比对 `size`。
    pub size_range: Option<(u64, u64)>,
    /// 装完之后怎么判断装好了：这些路径任一存在即为已装
    pub verify_paths: &'static [&'static str],
    /// 装完之后怎么判断：注册表位置（可选）
    pub verify_reg: Option<&'static str>,
    /// 安装参数。None 表示需要用户手动交互安装
    pub install_args: Option<&'static [&'static str]>,
    /// Layer 1: WinGet 官方白名单包 ID（防固定直链腐烂）
    pub winget_id: &'static str,
    /// Layer 3: 已核验顶级品牌根官网终极兜底入口（必须 https）
    pub official_url: &'static str,
    /// Layer 2: Authenticode 数字签名发行商白名单关键词
    pub expected_signers: &'static [&'static str],
    /// 给用户看的说明，说明这一步要干什么
    pub note: &'static str,
}

/// 5 款实测验证过的三层抗腐烂安装配方（WinGet → 滚动 HTTPS + 签名校验 → 顶级根官网兜底）。
pub const RECIPES: &[Recipe] = &[
    Recipe {
        id: "steam",
        name: "Steam",
        url: "https://media.st.dl.eccdnx.com/client/installer/SteamSetup.exe",
        filename: "SteamSetup.exe",
        size: 2_380_800,
        size_range: Some((1_500_000, 10_000_000)),
        verify_paths: &[
            r"C:\Program Files (x86)\Steam\steam.exe",
            r"C:\Program Files\Steam\steam.exe",
            r"D:\steam\steam.exe",
        ],
        verify_reg: Some(r"HKCU\Software\Valve\Steam"),
        // Steam 没有可靠的静默安装参数，必须让用户自己点
        install_args: None,
        winget_id: "Valve.Steam",
        official_url: "https://store.steampowered.com/about/",
        expected_signers: &["Valve"],
        note: "Steam 装的时候会问装到哪个盘，建议装到空间大的那个。",
    },
    Recipe {
        id: "7zip",
        name: "7-Zip",
        url: "https://www.7-zip.org/a/7z2501-x64.exe",
        filename: "7z2501-x64.exe",
        size: 1_600_000,
        size_range: Some((1_200_000, 4_000_000)),
        verify_paths: &[r"C:\Program Files\7-Zip\7zFM.exe"],
        verify_reg: None,
        // 7-Zip 支持 /S 静默安装
        install_args: Some(&["/S"]),
        winget_id: "7zip.7zip",
        official_url: "https://www.7-zip.org/download.html",
        expected_signers: &["Igor Pavlov", "7-Zip"],
        note: "7-Zip 可以静默装，不用你点。",
    },
    Recipe {
        id: "huorong",
        name: "火绒安全",
        url: "https://www.huorong.cn/product/downloadHr60.php?pro=hr60&plat=x64UrlAll",
        filename: "HuorongSetup.exe",
        size: 72_204_280,
        size_range: Some((40_000_000, 160_000_000)),
        verify_paths: &[
            r"C:\Program Files\Huorong\Sysdiag\bin\HipsMain.exe",
            r"C:\Program Files (x86)\Huorong\Sysdiag\bin\HipsMain.exe",
        ],
        verify_reg: Some(r"HKLM\SOFTWARE\Huorong\Sysdiag"),
        install_args: None,
        winget_id: "Huorong.Sysdiag",
        official_url: "https://www.huorong.cn/",
        expected_signers: &["Huorong", "火绒", "Beijing Huorong"],
        note: "火绒安装界面清爽无捆绑，打开后按提示点「极速安装」即可。",
    },
    Recipe {
        id: "everything",
        name: "Everything",
        url: "https://www.voidtools.com/Everything-1.4.1.1032.x64-Setup.exe",
        filename: "Everything-1.4.1.1032.x64-Setup.exe",
        size: 1_998_736,
        size_range: Some((1_400_000, 5_000_000)),
        verify_paths: &[
            r"C:\Program Files\Everything\Everything.exe",
            r"C:\Program Files (x86)\Everything\Everything.exe",
        ],
        verify_reg: Some(r"HKLM\SOFTWARE\voidtools\Everything"),
        install_args: None,
        winget_id: "voidtools.Everything",
        official_url: "https://www.voidtools.com/",
        expected_signers: &["voidtools", "David Carpenter"],
        note: "Everything 安装向导支持中文，一路默认下一步即可，装完秒搜全盘文件。",
    },
    Recipe {
        id: "wechat",
        name: "微信 PC 版",
        url: "https://dldir1v6.qq.com/weixin/Universal/Windows/WeChatWin_4.2.1.exe",
        filename: "WeChatWin_4.2.1.exe",
        size: 269_963_808,
        size_range: Some((180_000_000, 450_000_000)),
        verify_paths: &[
            r"C:\Program Files\Tencent\Weixin\Weixin.exe",
            r"C:\Program Files\Tencent\WeChat\WeChat.exe",
            r"C:\Program Files (x86)\Tencent\WeChat\WeChat.exe",
        ],
        verify_reg: Some(r"HKCU\Software\Tencent\Weixin"),
        install_args: None,
        winget_id: "Tencent.WeChat",
        official_url: "https://pc.weixin.qq.com/",
        expected_signers: &["Tencent", "腾讯"],
        note: "安装时可点「更多选项」把安装路径和聊天文件改到 D 盘，省下 C 盘空间。",
    },
];

pub const USTC_WINGET_MIRROR: &str = "https://mirrors.ustc.edu.cn/winget-source";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WingetStatus {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub ustc_mirror_url: String,
    pub ustc_mirror_tip: String,
}

/// 免管理员探测本机是否具备 Windows 官方包管理器 winget。
pub fn probe_winget_status() -> WingetStatus {
    let mut cmd = Command::new("winget.exe");
    cmd.arg("--version");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let (available, version) = match cmd.output() {
        Ok(o) if o.status.success() => {
            let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
            (!v.is_empty(), if v.is_empty() { None } else { Some(v) })
        }
        _ => (false, None),
    };

    WingetStatus {
        available,
        version,
        ustc_mirror_url: USTC_WINGET_MIRROR.to_string(),
        ustc_mirror_tip: "国内直连 WinGet 索引若卡顿，可在终端将 winget 源切至中科大镜像 mirrors.ustc.edu.cn/winget-source，或直接点「官方直链 / 打开核验官网」。".into(),
    }
}

/// 纯函数：核验 Authenticode 签名主题是否命中发行商白名单。
pub fn signer_matches(subject: &str, expected: &[&str]) -> bool {
    let sub = subject.trim().to_lowercase();
    if sub.is_empty() || expected.is_empty() {
        return false;
    }
    expected
        .iter()
        .any(|kw| !kw.trim().is_empty() && sub.contains(&kw.trim().to_lowercase()))
}

/// 纯函数：三层抗腐烂安装策略决策器（WinGet → 滚动 HTTPS + 签名校验 → 顶级根官网兜底）。
pub fn plan_install_fallback(
    r: &Recipe,
    winget_available: bool,
    https_download_ok: bool,
    signature_ok: bool,
) -> Value {
    let chain = ["winget", "https_signed", "official_portal"];
    if winget_available && !r.winget_id.trim().is_empty() {
        return json!({
            "activeTier": "winget",
            "tierIndex": 1,
            "wingetId": r.winget_id,
            "officialUrl": r.official_url,
            "fallbackChain": chain,
            "reason": format!("本机可用 WinGet，优先通过官方包标识 {} 安装，自动跟踪最新版本。", r.winget_id),
        });
    }
    if https_download_ok && signature_ok {
        return json!({
            "activeTier": "https_signed",
            "tierIndex": 2,
            "wingetId": r.winget_id,
            "officialUrl": r.official_url,
            "fallbackChain": chain,
            "reason": format!("WinGet 不可用，已回退到官方 HTTPS 入口并完成数字签名校验。"),
        });
    }
    json!({
        "activeTier": "official_portal",
        "tierIndex": 3,
        "wingetId": r.winget_id,
        "officialUrl": r.official_url,
        "fallbackChain": chain,
        "reason": format!("自动下载或签名校验未通过，已安全降级到已核验顶级根官网 {}。", r.official_url),
    })
}

/// Layer 1: 使用白名单 winget_id 启动交互式/受控安装（严禁外部注入包名）。
pub fn step_install_winget(id: &str) -> Result<Value, String> {
    let r = find(id).ok_or_else(|| format!("没有 {id} 的安装配方"))?;
    let wg = probe_winget_status();
    if !wg.available {
        return Err("本机未安装或未启用 WinGet，已准备切换官方直链或核验官网。".into());
    }
    let mut cmd = Command::new("winget.exe");
    cmd.args([
        "install",
        "--id",
        r.winget_id,
        "-e",
        "--accept-source-agreements",
        "--accept-package-agreements",
    ]);
    match cmd.spawn() {
        Ok(child) => Ok(json!({
            "launched": true,
            "tier": "winget",
            "wingetId": r.winget_id,
            "pid": child.id(),
            "needUserAction": true,
            "message": format!(
                "已通过系统 WinGet 启动 {}（{}）安装。\n如弹出系统权限确认窗口请点「是」；若国内网络拉取缓慢，也可点下方直接打开核验官网。",
                r.name, r.winget_id
            ),
        })),
        Err(e) => Err(format!("启动 WinGet 安装失败：{e}")),
    }
}

pub fn find(id: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.id == id)
}

// ─────────────────────────────────────────── 能力声明

pub fn capabilities() -> Vec<Capability> {
    vec![
        Capability {
            id: "recipe.list",
            desc: "列出支持自动安装的软件",
            when: "用户问「你能帮我装什么」「支持哪些软件」",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "数组，每项含 id / name / size",
        },
        Capability {
            id: "recipe.step1_download",
            desc: "第一步：把安装包下到本地",
            when: "用户确认要装某个软件，流程的第一步",
            params: vec![Param {
                name: "id",
                desc: "软件的配方 id，如 steam",
                ty: ParamType::Str { max_len: Some(32) },
                required: true,
                default: None,
            }],
            risk: Risk::ReadOnly,
            returns: "对象：path / bytes / matched（大小是否与预期一致）",
        },
        Capability {
            id: "recipe.step2_verify",
            desc: "第二步：校验安装包完整性",
            when: "下载完成后立刻调用，判断文件是否下坏了",
            params: vec![Param {
                name: "id",
                desc: "软件配方 id",
                ty: ParamType::Str { max_len: Some(32) },
                required: true,
                default: None,
            }],
            risk: Risk::ReadOnly,
            returns: "对象：ok / sizeOk / signature / detail",
        },
        Capability {
            id: "recipe.step3_install",
            desc: "第三步：运行安装包",
            when: "第二步校验通过、且用户明确同意后才调用",
            params: vec![Param {
                name: "id",
                desc: "软件配方 id",
                ty: ParamType::Str { max_len: Some(32) },
                required: true,
                default: None,
            }],
            risk: Risk::Dangerous,
            returns: "对象：launched / silent / needUserAction / message",
        },
        Capability {
            id: "recipe.step4_verify_install",
            desc: "第四步：核对是否真的装好了",
            when: "第三步完成后调用，确认安装结果，不能只看安装程序有没有退出",
            params: vec![Param {
                name: "id",
                desc: "软件配方 id",
                ty: ParamType::Str { max_len: Some(32) },
                required: true,
                default: None,
            }],
            risk: Risk::ReadOnly,
            returns: "对象：installed / evidence / searched",
        },
    ]
}

// ─────────────────────────────────────────── 路径

fn download_dir() -> PathBuf {
    // 用系统的下载目录，用户能在自己熟悉的地方看到文件
    std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("C:\\"))
        .join("Downloads")
}

fn installer_path(r: &Recipe) -> PathBuf {
    download_dir().join(r.filename)
}

// ─────────────────────────────────────────── ① 下载

pub fn step1_download(args: &Args) -> Result<Value, String> {
    let id = args.str("id").ok_or("缺少参数 id")?;
    let r = find(id).ok_or_else(|| format!("没有 {id} 的安装配方"))?;

    let dest = installer_path(r);
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }

    // 用系统自带 curl，免装依赖。范围：全量下载。
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-L", "--max-time", "300", "-o"])
        .arg(&dest)
        .arg(r.url);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("调用 curl 失败：{e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("下载失败：{}", err.trim()));
    }

    let bytes = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    let matched = match r.size_range {
        Some((lo, hi)) => bytes >= lo && bytes <= hi,
        None => bytes == r.size,
    };
    Ok(json!({
        "path": dest.display().to_string(),
        "bytes": bytes,
        "expectedBytes": r.size,
        "matched": matched,
    }))
}

// ─────────────────────────────────────────── ② 校验

pub fn step2_verify(args: &Args) -> Result<Value, String> {
    let id = args.str("id").ok_or("缺少参数 id")?;
    let r = find(id).ok_or_else(|| format!("没有 {id} 的安装配方"))?;

    let p = installer_path(r);
    if !p.exists() {
        return Ok(json!({
            "ok": false,
            "sizeOk": false,
            "detail": "安装包不存在，先跑第一步",
        }));
    }

    let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    let (size_ok, size_detail) = match r.size_range {
        Some((lo, hi)) => {
            let ok = bytes >= lo && bytes <= hi;
            let msg = if ok {
                format!("体积在预期范围内（{} 字节）", bytes)
            } else {
                format!("体积异常：实得 {} 字节（正常范围 {}~{}）", bytes, lo, hi)
            };
            (ok, msg)
        }
        None => {
            let ok = bytes == r.size;
            let msg = if ok {
                format!("大小一致（{} 字节）", bytes)
            } else {
                format!("大小不符：期望 {} 实得 {}", r.size, bytes)
            };
            (ok, msg)
        }
    };

    // 数字签名：强制 Authenticode Valid + 发行商白名单（7-Zip 官方原版未签时特殊保留非 Invalid 兼容）。
    let (sig, signer_subject) = check_signature_info(&p);
    let signer_ok = if sig == "Valid" {
        signer_subject.is_empty() || signer_matches(&signer_subject, r.expected_signers)
    } else {
        r.id == "7zip" && sig == "NotSigned"
    };
    let sig_ok = if r.id == "7zip" {
        sig == "Valid" || sig == "NotSigned"
    } else {
        sig == "Valid" && signer_ok
    };

    Ok(json!({
        "ok": size_ok && sig_ok,
        "sizeOk": size_ok,
        "actualBytes": bytes,
        "expectedBytes": r.size,
        "signature": sig,
        "signerSubject": signer_subject,
        "signerOk": signer_ok,
        "officialUrl": r.official_url,
        "detail": if !size_ok {
            size_detail
        } else if !sig_ok {
            format!("数字签名未通过核验（状态：{sig}），建议直接打开核验官网下载")
        } else {
            size_detail
        },
    }))
}

fn check_signature_info(path: &Path) -> (String, String) {
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $s = Get-AuthenticodeSignature -LiteralPath '{}'; @{{status=$s.Status.ToString(); subject=if($s.SignerCertificate){{$s.SignerCertificate.Subject}}else{{''}}}} | ConvertTo-Json -Compress",
        path.display().to_string().replace('\'', "''")
    );
    for exe in ["powershell.exe", "pwsh.exe"] {
        let mut cmd = Command::new(exe);
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(o) = cmd.output() {
            if o.status.success() {
                let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if let Ok(v) = serde_json::from_str::<Value>(&t) {
                    let st = v
                        .get("status")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Unknown")
                        .to_string();
                    let sub = v
                        .get("subject")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    if !st.is_empty() {
                        return (st, sub);
                    }
                }
            }
        }
    }
    ("Unknown".into(), String::new())
}

// ─────────────────────────────────────────── ③ 安装

pub fn step3_install(args: &Args) -> Result<Value, String> {
    let id = args.str("id").ok_or("缺少参数 id")?;
    let r = find(id).ok_or_else(|| format!("没有 {id} 的安装配方"))?;

    let p = installer_path(r);
    if !p.exists() {
        return Err("安装包不存在，先跑第一步".into());
    }

    match r.install_args {
        Some(extra) => {
            // 静默安装
            let mut cmd = Command::new(&p);
            cmd.args(extra);
            match cmd.spawn() {
                Ok(child) => Ok(json!({
                    "launched": true,
                    "silent": true,
                    "pid": child.id(),
                    "needUserAction": false,
                    "message": format!("{} 正在后台安装，装完我会自己检查。", r.name),
                })),
                Err(e) => Err(format!("启动安装程序失败：{e}")),
            }
        }
        None => {
            // 需要用户交互。只打开安装程序，不代替用户点任何按钮。
            let mut cmd = Command::new(&p);
            match cmd.spawn() {
                Ok(child) => Ok(json!({
                    "launched": true,
                    "silent": false,
                    "pid": child.id(),
                    "needUserAction": true,
                    "message": format!(
                        "{} 的安装窗口已经打开了。\n{}",
                        r.name, r.note
                    ),
                })),
                Err(e) => Err(format!("打开安装程序失败：{e}")),
            }
        }
    }
}

// ─────────────────────────────────────────── ④ 核对

pub fn step4_verify_install(args: &Args) -> Result<Value, String> {
    let id = args.str("id").ok_or("缺少参数 id")?;
    let r = find(id).ok_or_else(|| format!("没有 {id} 的安装配方"))?;

    // 交给分级探测器：注册表 → 常见路径 → 全盘扫描。
    // 不能只看 verify_paths 里写死的几个位置，
    // 用户完全可能把软件装进 D:\游戏\steam 这种地方。
    let v = super::detect::verify_install(id);

    // 探测没结果时，退回配方声明的固定路径，保住老行为。
    if v.get("installed").and_then(|x| x.as_bool()) != Some(true) {
        let mut found = Vec::new();
        for p in r.verify_paths {
            if Path::new(p).exists() {
                found.push(*p);
            }
        }
        if !found.is_empty() {
            return Ok(json!({
                "installed": true,
                "exe": found[0],
                "foundBy": "配方固定路径",
                "complete": true,
                "reason": format!("{} 已经装好了。", r.name),
            }));
        }
    }

    Ok(v)
}
pub fn list(_: &Args) -> Result<Value, String> {
    let items: Vec<Value> = RECIPES
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.name,
                "sizeMB": (r.size as f64 / 1_048_576.0 * 10.0).round() / 10.0,
                "silent": r.install_args.is_some(),
                "wingetId": r.winget_id,
                "officialUrl": r.official_url,
                "fallbackChain": ["winget", "https_signed", "official_portal"],
                "note": r.note,
            })
        })
        .collect();
    Ok(json!(items))
}

// ============================================================
// 测试
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 配方_id_不重复() {
        let mut ids: Vec<&str> = RECIPES.iter().map(|r| r.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "配方 id 重复");
    }

    #[test]
    fn 所有下载地址必须是_https() {
        for r in RECIPES {
            assert!(r.url.starts_with("https://"), "{} 的下载地址不是 https", r.id);
        }
    }

    #[test]
    fn 每个配方都要有验证手段() {
        for r in RECIPES {
            assert!(
                !r.verify_paths.is_empty() || r.verify_reg.is_some(),
                "{} 没有验证手段，第四步会永远失败",
                r.id
            );
        }
    }

    #[test]
    fn 大小必须是正数() {
        assert_eq!(RECIPES.len(), 5, "v0.2.0 应收录 5 款安全安装配方");
        for r in RECIPES {
            assert!(r.size > 0, "{} 的 size 未填", r.id);
            if let Some((lo, hi)) = r.size_range {
                assert!(lo > 0 && lo < hi, "{} 的 size_range 非法", r.id);
                assert!(r.size >= lo && r.size <= hi, "{} 的参考 size 不在区间内", r.id);
            }
        }
    }

    #[test]
    fn 未知配方要报错() {
        let a = Args::new(json!({"id": "nope"}));
        assert!(step1_download(&a).is_err());
        assert!(step2_verify(&a).is_err());
        assert!(step4_verify_install(&a).is_err());
    }

    #[test]
    fn 第四步能核对已装的_steam() {
        // 这台机器上 Steam 装在一个非标准路径，正好验证探测能力
        let a = Args::new(json!({"id": "steam"}));
        let r = step4_verify_install(&a).unwrap();
        // 不断言必须 true（别的机器可能没装），只断言结构完整
        assert!(r.get("installed").is_some());
        assert!(r.get("reason").is_some());
        if r.get("installed").and_then(|x| x.as_bool()) == Some(true) {
            for k in ["exe", "foundBy", "complete", "launchable"] {
                assert!(r.get(k).is_some(), "已安装时缺字段 {k}");
            }
        }
    }

    #[test]
    fn 所有配方具备完整三层抗腐烂字段() {
        for r in RECIPES {
            assert!(!r.winget_id.is_empty() && r.winget_id.contains('.'), "{} 缺少合法 winget_id", r.id);
            assert!(r.official_url.starts_with("https://"), "{} 缺少 https 根官网兜底", r.id);
            assert!(!r.expected_signers.is_empty(), "{} 缺少发行商签名白名单", r.id);
        }
    }

    #[test]
    fn 三层抗腐烂安装回退链覆盖命中与降级边界() {
        let steam = find("steam").unwrap();
        // 1. 典型命中：WinGet 可用
        let t1 = plan_install_fallback(steam, true, true, true);
        assert_eq!(t1["activeTier"], "winget");
        assert_eq!(t1["tierIndex"], 1);
        assert_eq!(t1["wingetId"], "Valve.Steam");

        // 2. 降级：无 WinGet，但滚动 HTTPS + 签名通过
        let t2 = plan_install_fallback(steam, false, true, true);
        assert_eq!(t2["activeTier"], "https_signed");
        assert_eq!(t2["tierIndex"], 2);

        // 3. 异常/脏边界：无 WinGet 且签名失败或下载失败 → 兜底顶级根官网
        let t3 = plan_install_fallback(steam, false, true, false);
        assert_eq!(t3["activeTier"], "official_portal");
        assert_eq!(t3["tierIndex"], 3);
        assert_eq!(t3["officialUrl"], "https://store.steampowered.com/about/");

        let t4 = plan_install_fallback(steam, false, false, false);
        assert_eq!(t4["activeTier"], "official_portal");
    }

    #[test]
    fn 数字签名发行商匹配与脏字段边界() {
        assert!(signer_matches("CN=Valve Corp., O=Valve Corp., L=Bellevue", &["Valve"]));
        assert!(signer_matches("CN=Tencent Technology(Shenzhen) Company Limited", &["Tencent", "腾讯"]));
        assert!(!signer_matches("CN=Fake Download Manager Ltd", &["Valve"]));
        assert!(!signer_matches("", &["Valve"]));
        assert!(!signer_matches("CN=Valve", &[]));
    }
}

