// ============================================================
// capability/hw.rs —— 硬件能力
//
// 复用 assets/hardware.ps1（已验证 585ms 出完整 JSON），
// 不重复造轮子，也保证和「配置详情」页看到的是同一份数据。
// ============================================================

use super::{Args, Capability, Risk};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn capabilities() -> Vec<Capability> {
    vec![
        Capability {
            id: "hw.all",
            desc: "读这台机器的完整配置：CPU、内存、显卡、硬盘、系统版本",
            when: "用户问「我这台什么配置」「电脑怎么样」「我的机器行不行」时用这个",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象，含 cpu/memory/gpus/disks/environment 五个字段",
        },
        Capability {
            id: "hw.diagnose",
            desc: "按五项硬阈值全面体检卡顿根因：内存空闲、C盘剩余、磁盘响应时间、磁盘活动率、CPU是否降频",
            when: "用户说电脑卡、变慢、卡顿、反应迟钝，需要查真正瓶颈时用这个",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：metrics（各项实测值）与 findings（命中的卡顿原因列表）",
        },
        Capability {
            id: "hw.cpu",
            desc: "读处理器型号、核心数、主频",
            when: "用户单独问 CPU，或需要判断 CPU 强弱",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：name / physicalCores / logicalCores / baseMhz / avx2",
        },
        Capability {
            id: "hw.mem",
            desc: "读内存总量、空闲、条数、频率",
            when: "用户问「内存够不够」「为什么卡」，或需要判断能不能跑某软件",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：totalBytes / freeBytes / moduleCount / moduleSpeedMhz",
        },
        Capability {
            id: "hw.gpu",
            desc: "读显卡型号与可用显存",
            when: "用户问能不能玩游戏、能不能跑 AI、问显卡型号",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "数组，每项含 name / vendor / vramBytes / vramSource",
        },
        Capability {
            id: "hw.disk",
            desc: "读所有固定硬盘的容量与剩余空间",
            when: "用户问「C盘还剩多少」「空间够不够装某个东西」",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "数组，每项含 letter / totalBytes / freeBytes",
        },
        Capability {
            id: "hw.disk_health",
            desc: "只读检测物理硬盘的健康状态、介质类型（SSD/HDD）、接口与可用温度/损耗指标",
            when: "用户问「硬盘健康吗」「硬盘是不是快坏了」「硬盘温度高不高」「有没有坏道」",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：overall / disks / summary",
        },
        Capability {
            id: "hw.battery",
            desc: "只读检测笔记本电池当前电量、供电状态、满充容量与健康损耗（台式机自动识别跳过）",
            when: "用户问「电池健康度」「电池损耗多少」「续航怎么变短了」",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：present / isDesktop / chargePct / healthPct / wearPct / summary",
        },
        Capability {
            id: "hw.peripherals",
            desc: "免管理员只读体检设备管理器黄叹号设备、音频输出通道（识别外接显示器 HDMI 抢声音）与打印机状态/卡死队列",
            when: "用户问「电脑没声音怎么回事」「打印机脱机或卡任务」「设备管理器有黄叹号」「外设连不上」",
            params: vec![],
            risk: Risk::ReadOnly,
            returns: "对象：problemDevices / problemCount / audioDevices / hdmiAudioWarning / printers / offlinePrinters / stuckPrintJobs / issueCount / clean / summary / guidance",
        },
    ]
}

// ─────────────────────────────────────────── 采集

fn script_path() -> Option<PathBuf> {
    // 开发时：src-tauri/../assets/hardware.ps1
    // 打包后：exe 同级
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.join("assets").join("hardware.ps1"));
    if let Some(p) = dev {
        if p.exists() {
            return Some(p);
        }
    }
    let packed = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .map(|d| d.join("hardware.ps1"));
    packed.filter(|p| p.exists())
}

fn run_ps(script: &PathBuf) -> Result<Value, String> {
    // pwsh 优先，回落 powershell。小白机器上 PS7 常常没装。
    for exe in ["pwsh.exe", "powershell.exe"] {
        let mut cmd = Command::new(exe);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        if let Ok(o) = cmd.output() {
            if o.status.success() {
                let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if text.starts_with('{') {
                    return serde_json::from_str(&text)
                        .map_err(|e| format!("采集结果解析失败：{e}"));
                }
            }
        }
    }
    Err("采集脚本执行失败（PowerShell 可能被策略拦截）".into())
}

fn run_ps_inline(code: &str) -> Result<Value, String> {
    for exe in ["pwsh.exe", "powershell.exe"] {
        let mut cmd = Command::new(exe);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            code,
        ]);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        if let Ok(o) = cmd.output() {
            if o.status.success() {
                let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if text.starts_with('{') {
                    return serde_json::from_str(&text)
                        .map_err(|e| format!("体检结果解析失败：{e}"));
                }
            }
        }
    }
    Err("无法读取系统性能指标".into())
}

fn profile() -> Result<Value, String> {
    let p = script_path().ok_or_else(|| "找不到 hardware.ps1".to_string())?;
    run_ps(&p)
}

// ─────────────────────────────────────────── 实现

pub fn all(_: &Args) -> Result<Value, String> {
    profile()
}

/// 五项硬编码卡顿阈值判定（纯函数，便于单测）：
///   1. 内存空闲 < 15%      → 内存吃紧会卡
///   2. C 盘剩余 < 10%      → 系统盘满会拖慢
///   3. 磁盘响应时间 > 50ms  → 硬盘响应慢/老化
///   4. 磁盘活动时间 >= 95%  → 硬盘满载，瓶颈在硬盘不在 CPU/内存
///   5. CPU 频率 < 基频 50%  → CPU 严重降频
pub fn evaluate_lag_findings(metrics: &Value) -> Vec<Value> {
    let mut findings = Vec::new();

    if let Some(pct) = metrics.get("memFreePct").and_then(|v| v.as_f64()) {
        if pct < 15.0 {
            let free_gb = metrics.get("memFreeGb").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let total_gb = metrics.get("memTotalGb").and_then(|v| v.as_f64()).unwrap_or(0.0);
            findings.push(json!({
                "key": "mem_low",
                "severity": "high",
                "title": "内存不够用",
                "detail": format!("空闲只剩 {:.1} GB / {:.1} GB（{:.0}%，低于 15% 就会明显发卡）", free_gb, total_gb, pct),
                "advice": "关掉不用的浏览器标签页或后台占内存程序。",
            }));
        }
    }

    if let Some(pct) = metrics.get("cFreePct").and_then(|v| v.as_f64()) {
        if pct < 10.0 {
            let free_gb = metrics.get("cFreeGb").and_then(|v| v.as_f64()).unwrap_or(0.0);
            findings.push(json!({
                "key": "c_disk_low",
                "severity": "high",
                "title": "C 盘快满了",
                "detail": format!("C 盘只剩 {:.1} GB（占比 {:.0}%，低于 10% 会拖慢系统）", free_gb, pct),
                "advice": "先清理下载目录和回收站，或把大文件移到别的盘。",
            }));
        }
    }

    if let Some(ms) = metrics.get("diskRespMs").and_then(|v| v.as_f64()) {
        if ms > 50.0 {
            findings.push(json!({
                "key": "disk_slow",
                "severity": "high",
                "title": "硬盘响应太慢",
                "detail": format!("当前磁盘平均响应时间 {:.0} ms（超过 50 ms 说明硬盘吃力或老化）", ms),
                "advice": "如果在同时下载/杀毒先等它跑完；长期高于 50 ms 通常是机械盘或老化固态导致。",
            }));
        }
    }

    if let Some(active) = metrics.get("diskActivePct").and_then(|v| v.as_f64()) {
        if active >= 95.0 {
            findings.push(json!({
                "key": "disk_busy",
                "severity": "high",
                "title": "硬盘满载（100% 忙）",
                "detail": format!("磁盘活动时间 {:.0}%，卡顿瓶颈在硬盘读写，不在 CPU 或内存", active),
                "advice": "打开任务管理器按「磁盘」排序，看看是哪个程序在狂读写硬盘。",
            }));
        }
    }

    if let (Some(cur), Some(base)) = (
        metrics.get("cpuCurMhz").and_then(|v| v.as_f64()),
        metrics.get("cpuBaseMhz").and_then(|v| v.as_f64()),
    ) {
        if base > 0.0 && cur > 0.0 && (cur / base) < 0.5 {
            findings.push(json!({
                "key": "cpu_throttle",
                "severity": "high",
                "title": "处理器正在降频",
                "detail": format!("当前频率 {:.0} MHz，不到基准 {:.0} MHz 的一半（{:.0}%）", cur, base, cur / base * 100.0),
                "advice": "检查笔记本是否插上电源、散热风口有没有被堵住，或电源模式是不是切到了省电。",
            }));
        }
    }

    findings
}

pub fn diagnose(_: &Args) -> Result<Value, String> {
    let ps = r#"
$ErrorActionPreference = 'SilentlyContinue'
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$os  = Get-CimInstance Win32_OperatingSystem | Select-Object -First 1
$c   = Get-CimInstance Win32_LogicalDisk | Where-Object { $_.DeviceID -eq 'C:' } | Select-Object -First 1
$d   = Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk | Where-Object { $_.Name -eq '_Total' } | Select-Object -First 1

$memTotalGb = if ($os.TotalVisibleMemorySize) { [math]::Round($os.TotalVisibleMemorySize / 1048576, 2) } else { $null }
$memFreeGb  = if ($os.FreePhysicalMemory) { [math]::Round($os.FreePhysicalMemory / 1048576, 2) } else { $null }
$memFreePct = if ($os.TotalVisibleMemorySize) { [math]::Round(($os.FreePhysicalMemory / $os.TotalVisibleMemorySize) * 100, 1) } else { $null }

$cTotalGb   = if ($c.Size) { [math]::Round($c.Size / 1GB, 2) } else { $null }
$cFreeGb    = if ($c.FreeSpace) { [math]::Round($c.FreeSpace / 1GB, 2) } else { $null }
$cFreePct   = if ($c.Size) { [math]::Round(($c.FreeSpace / $c.Size) * 100, 1) } else { $null }

$diskRespMs = if ($null -ne $d.AvgDiskSecPerTransfer) { [math]::Round([double]$d.AvgDiskSecPerTransfer * 1000, 1) } else { $null }
$diskActPct = if ($null -ne $d.PercentDiskTime) { [math]::Min(100, [math]::Round([double]$d.PercentDiskTime, 1)) } else { $null }

[pscustomobject]@{
  cpuCurMhz     = if ($cpu.CurrentClockSpeed) { [int]$cpu.CurrentClockSpeed } else { $null }
  cpuBaseMhz    = if ($cpu.MaxClockSpeed) { [int]$cpu.MaxClockSpeed } else { $null }
  memTotalGb    = $memTotalGb
  memFreeGb     = $memFreeGb
  memFreePct    = $memFreePct
  cTotalGb      = $cTotalGb
  cFreeGb       = $cFreeGb
  cFreePct      = $cFreePct
  diskRespMs    = $diskRespMs
  diskActivePct = $diskActPct
} | ConvertTo-Json -Compress
"#;

    let metrics = run_ps_inline(ps)?;
    let findings = evaluate_lag_findings(&metrics);
    Ok(json!({
        "metrics": metrics,
        "findings": findings,
        "healthy": findings.is_empty(),
    }))
}

pub fn cpu(_: &Args) -> Result<Value, String> {
    let v = profile()?;
    v.get("cpu")
        .cloned()
        .ok_or_else(|| "没读到 CPU 信息".to_string())
}

pub fn mem(_: &Args) -> Result<Value, String> {
    let v = profile()?;
    v.get("memory")
        .cloned()
        .ok_or_else(|| "没读到内存信息".to_string())
}

pub fn gpu(_: &Args) -> Result<Value, String> {
    let v = profile()?;
    let gpus = v.get("gpus").cloned().unwrap_or_else(|| json!([]));

    // 核显的 AdapterRAM 是共享内存切片，虚高且无意义。
    // 这里只保留独显，并把可用显存算出来。
    let list = gpus.as_array().cloned().unwrap_or_default();
    let discrete: Vec<Value> = list
        .into_iter()
        .filter(|g| {
            matches!(
                g.get("vendor").and_then(|v| v.as_str()),
                Some("nvidia") | Some("amd")
            )
        })
        .map(|g| {
            let vram = g.get("vramBytes").and_then(|v| v.as_i64()).unwrap_or(0);
            // 驱动预留约 0.98GB，实测 RTX 4060 标称 8.0GB 实际可用 7.02GB
            let usable = (vram - 1_052_000_000).max(0);
            json!({
                "name": g.get("name"),
                "vendor": g.get("vendor"),
                "vramBytes": vram,
                "usableVramBytes": usable,
                "vramSource": g.get("vramSource"),
            })
        })
        .collect();

    Ok(json!({
        "discrete": discrete,
        "hasDiscreteGpu": !discrete.is_empty(),
    }))
}

pub fn disk(_: &Args) -> Result<Value, String> {
    let v = profile()?;
    let disks = v.get("disks").cloned().unwrap_or_else(|| json!([]));

    // 附上剩余比例，判断「够不够」时能直接用
    let list: Vec<Value> = disks
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|d| {
            let total = d.get("totalBytes").and_then(|v| v.as_i64()).unwrap_or(0);
            let free = d.get("freeBytes").and_then(|v| v.as_i64()).unwrap_or(0);
            let ratio = if total > 0 {
                (free as f64 / total as f64 * 100.0).round() / 100.0
            } else {
                0.0
            };
            json!({
                "letter": d.get("letter"),
                "label": d.get("label"),
                "totalBytes": total,
                "freeBytes": free,
                "freeRatio": ratio,
            })
        })
        .collect();

    Ok(json!(list))
}

/// 纯函数：根据 Get-PhysicalDisk + Get-StorageReliabilityCounter 原始数据评估硬盘健康。
pub fn evaluate_disk_health(raw_disks: &[Value]) -> Value {
    let mut disks = Vec::new();
    let mut worst = "ok";

    for d in raw_disks {
        let name = d.get("name").and_then(|v| v.as_str()).unwrap_or("未知硬盘").trim();
        let media = d.get("mediaType").and_then(|v| v.as_str()).unwrap_or("Unknown");
        let bus = d.get("busType").and_then(|v| v.as_str()).unwrap_or("Unknown");
        let health = d.get("health").and_then(|v| v.as_str()).unwrap_or("Unknown");
        let status = d.get("status").and_then(|v| v.as_str()).unwrap_or("Unknown");
        let size_bytes = d.get("sizeBytes").and_then(|v| v.as_i64()).unwrap_or(0);
        let temp_c = d.get("temperatureC").and_then(|v| v.as_i64()).filter(|&t| t > 0 && t < 150);
        let wear_pct = d.get("wearPct").and_then(|v| v.as_i64()).filter(|&w| (0..=100).contains(&w));
        let read_err = d.get("readErrors").and_then(|v| v.as_i64());

        let mut issues: Vec<String> = Vec::new();
        let mut level = "ok";

        let h_low = health.to_ascii_lowercase();
        if h_low == "unhealthy" {
            level = "danger";
            issues.push("系统报告硬盘状态异常（Unhealthy），存在损坏风险".into());
        } else if h_low == "warning" {
            level = "warn";
            issues.push("系统报告硬盘存在预警（Warning）".into());
        }

        if let Some(err) = read_err {
            if err > 0 {
                level = "danger";
                issues.push(format!("检测到 {err} 次未纠正读取错误"));
            }
        }
        if let Some(w) = wear_pct {
            if w >= 90 {
                level = "danger";
                issues.push(format!("固态盘磨损度已达 {w}%，寿命接近尾声"));
            } else if w >= 75 {
                if level == "ok" {
                    level = "warn";
                }
                issues.push(format!("固态盘磨损度 {w}%，建议养成定期备份习惯"));
            }
        }
        if let Some(t) = temp_c {
            if t >= 70 {
                if level == "ok" {
                    level = "warn";
                }
                issues.push(format!("当前温度 {t}°C 偏高，注意机箱/笔记本散热"));
            }
        }

        if level == "danger" || (level == "warn" && worst == "ok") {
            worst = level;
        }

        let advice = match level {
            "danger" => "建议立刻把重要照片、文档备份到 U 盘或网盘，不要再继续高强度写入。",
            "warn" => "目前还能正常使用，但建议定期备份重要资料并留意后续温度或卡顿。",
            _ => "硬盘健康状态正常。",
        };

        disks.push(json!({
            "name": name,
            "mediaType": media,
            "busType": bus,
            "health": health,
            "status": status,
            "sizeBytes": size_bytes,
            "temperatureC": temp_c,
            "wearPct": wear_pct,
            "readErrors": read_err,
            "level": level,
            "issues": issues,
            "advice": advice,
        }));
    }

    let summary = if disks.is_empty() {
        "未读到物理硬盘健康信息，可能是系统存储服务受限。"
    } else {
        match worst {
            "danger" => "发现硬盘存在严重健康风险，请优先备份重要资料。",
            "warn" => "发现硬盘存在轻度预警项，建议关注并定期备份。",
            _ => "所有物理硬盘健康状态均正常。",
        }
    };

    json!({
        "overall": worst,
        "disks": disks,
        "summary": summary,
    })
}

pub fn disk_health(_: &Args) -> Result<Value, String> {
    let ps = "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); \
        $disks=@(); \
        try { $pds=Get-PhysicalDisk -ErrorAction SilentlyContinue; \
            foreach($d in $pds){ \
                $temp=$null; $wear=$null; $err=$null; \
                try { $rc=$d | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue; \
                    if($rc){ $temp=$rc.Temperature; $wear=$rc.Wear; $err=$rc.ReadErrorsUncorrected } \
                } catch {}; \
                $disks += @{name=[string]$d.FriendlyName;mediaType=[string]$d.MediaType;busType=[string]$d.BusType;health=[string]$d.HealthStatus;status=[string]$d.OperationalStatus;sizeBytes=[int64]$d.Size;temperatureC=$temp;wearPct=$wear;readErrors=$err} \
            } \
        } catch {}; \
        @{disks=$disks} | ConvertTo-Json -Depth 4 -Compress";

    let raw = run_ps_inline(ps)?;
    let list = match raw.get("disks") {
        Some(Value::Array(arr)) => arr.clone(),
        Some(v) if v.is_object() => vec![v.clone()],
        _ => vec![],
    };
    Ok(evaluate_disk_health(&list))
}

/// 纯函数：根据 Win32_Battery + WMI 电池数据评估电池健康（台式机自动跳过）。
pub fn evaluate_battery(raw: &Value) -> Value {
    let present = raw.get("present").and_then(|v| v.as_bool()).unwrap_or(false);
    if !present {
        return json!({
            "present": false,
            "isDesktop": true,
            "summary": "当前设备未检测到电池（通常是台式机），无需检查电池损耗。",
        });
    }

    let name = raw.get("name").and_then(|v| v.as_str()).unwrap_or("笔记本电池");
    let charge_pct = raw.get("chargePct").and_then(|v| v.as_i64());
    let status_code = raw.get("batteryStatus").and_then(|v| v.as_i64()).unwrap_or(0);
    let power_state = match status_code {
        1 => "正在使用电池供电（未插电）",
        2 => "已接通电源",
        3 => "已充满电",
        4 | 5 => "电量偏低，建议插电",
        6 | 7 | 8 | 9 => "正在充电",
        _ => "状态未知",
    };

    let design_mwh = raw.get("designMwh").and_then(|v| v.as_i64()).filter(|&n| n > 0);
    let full_mwh = raw.get("fullMwh").and_then(|v| v.as_i64()).filter(|&n| n > 0);
    let cycle_count = raw.get("cycleCount").and_then(|v| v.as_i64()).filter(|&n| n > 0);

    let (health_pct, wear_pct, grade, advice) = match (design_mwh, full_mwh) {
        (Some(des), Some(full)) => {
            let hp = ((full as f64 / des as f64) * 100.0).clamp(0.0, 100.0);
            let hp_round = (hp * 10.0).round() / 10.0;
            let wp_round = ((100.0 - hp_round) * 10.0).round() / 10.0;
            if hp_round >= 80.0 {
                (Some(hp_round), Some(wp_round), "good", "电池健康度良好，可正常使用。")
            } else if hp_round >= 60.0 {
                (Some(hp_round), Some(wp_round), "fair", "电池有一定自然损耗，不插电续航会比新机短一些，插电使用不受影响。")
            } else {
                (Some(hp_round), Some(wp_round), "worn", "电池损耗较明显，离电续航会显著下降；如经常外出携带，可联系品牌官方售后更换电池。")
            }
        }
        _ => (
            None,
            None,
            "partial",
            "部分笔记本驱动限制普通权限读取出厂设计容量；如需查看完整出厂损耗，可在管理员终端运行 `powercfg /batteryreport` 生成系统官方电池报告。",
        ),
    };

    json!({
        "present": true,
        "isDesktop": false,
        "name": name,
        "chargePct": charge_pct,
        "powerState": power_state,
        "designMwh": design_mwh,
        "fullMwh": full_mwh,
        "cycleCount": cycle_count,
        "healthPct": health_pct,
        "wearPct": wear_pct,
        "grade": grade,
        "summary": advice,
    })
}

pub fn battery(_: &Args) -> Result<Value, String> {
    let ps = "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); \
        $b=Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1; \
        if(-not $b){ @{present=$false} | ConvertTo-Json -Compress } \
        else { \
            $des=$null; $full=$null; $cyc=$null; \
            if($b.DesignCapacity){ $des=[int64]$b.DesignCapacity }; \
            if($b.FullChargeCapacity){ $full=[int64]$b.FullChargeCapacity }; \
            try { $s=Get-CimInstance -Namespace root\\wmi -ClassName BatteryStaticData -ErrorAction SilentlyContinue | Select-Object -First 1; if($s -and $s.DesignedCapacity){ $des=[int64]$s.DesignedCapacity } } catch {}; \
            try { $f=Get-CimInstance -Namespace root\\wmi -ClassName BatteryFullChargedCapacity -ErrorAction SilentlyContinue | Select-Object -First 1; if($f -and $f.FullChargedCapacity){ $full=[int64]$f.FullChargedCapacity } } catch {}; \
            try { $c=Get-CimInstance -Namespace root\\wmi -ClassName BatteryCycleCount -ErrorAction SilentlyContinue | Select-Object -First 1; if($c -and $c.CycleCount){ $cyc=[int64]$c.CycleCount } } catch {}; \
            @{present=$true;name=[string]$b.Name;chargePct=$b.EstimatedChargeRemaining;batteryStatus=$b.BatteryStatus;designMwh=$des;fullMwh=$full;cycleCount=$cyc} | ConvertTo-Json -Compress \
        }";

    let raw = run_ps_inline(ps)?;
    Ok(evaluate_battery(&raw))
}

// ─────────────────────────────────────────── 外设与音画异常体检（hw.peripherals）

pub fn evaluate_peripherals(
    raw_devices: &[Value],
    raw_audio: &[Value],
    raw_printers: &[Value],
    raw_jobs: &[Value],
) -> Value {
    let mut problem_devices: Vec<Value> = Vec::new();
    for d in raw_devices {
        let name = d.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let class = d.get("class").and_then(|v| v.as_str()).unwrap_or("").trim();
        let status = d.get("status").and_then(|v| v.as_str()).unwrap_or("").trim();
        let err_code = d.get("errorCode").and_then(|v| v.as_i64()).unwrap_or(0);
        if name.is_empty() || err_code <= 0 {
            continue;
        }
        problem_devices.push(json!({
            "name": name,
            "class": if class.is_empty() { "未分类设备" } else { class },
            "status": if status.is_empty() { "Error" } else { status },
            "errorCode": err_code,
        }));
    }

    let mut audio_devices: Vec<Value> = Vec::new();
    let mut has_hdmi_audio = false;
    let mut has_regular_audio = false;
    for a in raw_audio {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let status = a.get("status").and_then(|v| v.as_str()).unwrap_or("OK").trim();
        let low = name.to_ascii_lowercase();
        let is_hdmi = low.contains("nvidia high definition")
            || low.contains("amd high definition")
            || low.contains("intel(r) display audio")
            || low.contains("hdmi")
            || low.contains("display audio");
        if is_hdmi {
            has_hdmi_audio = true;
        } else {
            has_regular_audio = true;
        }
        audio_devices.push(json!({
            "name": name,
            "status": if status.is_empty() { "OK" } else { status },
            "isDisplayAudio": is_hdmi,
        }));
    }
    let hdmi_audio_warning = has_hdmi_audio && has_regular_audio;

    let mut printers: Vec<Value> = Vec::new();
    let mut offline_printers: Vec<Value> = Vec::new();
    for p in raw_printers {
        let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let status = p.get("status").and_then(|v| v.as_str()).unwrap_or("Normal").trim();
        let port = p.get("port").and_then(|v| v.as_str()).unwrap_or("").trim();
        let low_status = status.to_ascii_lowercase();
        let is_virtual = name.to_ascii_lowercase().contains("microsoft print to pdf")
            || name.to_ascii_lowercase().contains("onenote")
            || name.to_ascii_lowercase().contains("xps")
            || name.to_ascii_lowercase().contains("fax");
        let is_offline = !is_virtual
            && (low_status.contains("offline")
                || low_status.contains("error")
                || low_status.contains("paused")
                || low_status.contains("paper"));
        let entry = json!({
            "name": name,
            "status": status,
            "port": port,
            "isVirtual": is_virtual,
            "abnormal": is_offline,
        });
        if is_offline {
            offline_printers.push(entry.clone());
        }
        printers.push(entry);
    }

    let mut stuck_jobs: Vec<Value> = Vec::new();
    for j in raw_jobs {
        let printer = j.get("printer").and_then(|v| v.as_str()).unwrap_or("").trim();
        if printer.is_empty() {
            continue;
        }
        let job_status = j.get("jobStatus").and_then(|v| v.as_str()).unwrap_or("Queued").trim();
        stuck_jobs.push(json!({
            "printer": printer,
            "jobStatus": job_status,
        }));
    }

    let problem_count = problem_devices.len();
    let issue_count = problem_count + offline_printers.len() + stuck_jobs.len();
    let clean = issue_count == 0;

    let summary = if clean && !hdmi_audio_warning {
        format!(
            "外设体检通过：未检出设备管理器黄叹号异常，识别到 {} 个音频设备、{} 台打印机且无卡死打印队列。",
            audio_devices.len(),
            printers.len()
        )
    } else if clean && hdmi_audio_warning {
        format!(
            "未检出黄叹号设备与卡死打印队列，但同时存在显示器 HDMI 音频与本机声卡（共 {} 个音频通道），若没声音优先点右下角小喇叭切回扬声器/耳机。",
            audio_devices.len()
        )
    } else {
        format!(
            "外设体检发现 {} 处异常：黄叹号设备 {} 个、异常/脱机打印机 {} 台、滞留打印任务 {} 条。",
            issue_count,
            problem_count,
            offline_printers.len(),
            stuck_jobs.len()
        )
    };

    let mut guidance: Vec<&'static str> = Vec::new();
    if problem_count > 0 {
        guidance.push("设备管理器有黄叹号（错误码非 0）的设备，优先去电脑或主板品牌官网重装对应驱动，切勿用第三方驱动精灵全家桶。");
    }
    if hdmi_audio_warning {
        guidance.push("外接显示器时常出现系统自动把声音切去无喇叭显示器（HDMI Audio）：点右下角音量图标右侧「>」，把输出设备切回「扬声器 (Realtek)」或耳机。");
    }
    if !offline_printers.is_empty() || !stuck_jobs.is_empty() {
        guidance.push("打印机脱机或卡任务时，先检查电源与 USB/Wi-Fi 连接，在「设置 → 蓝牙和其他设备 → 打印机和扫描仪」打开打印队列清空积压任务，再重启打印机。");
    }
    if guidance.is_empty() {
        guidance.push("当前未见驱动报错或卡单；若蓝牙开关消失或外接屏无画面，可直接问我「蓝牙消失」或「外接显示器没画面」看分步急救。");
    }

    json!({
        "problemDevices": problem_devices,
        "problemCount": problem_count,
        "audioDevices": audio_devices,
        "hdmiAudioWarning": hdmi_audio_warning,
        "printers": printers,
        "offlinePrinters": offline_printers,
        "stuckPrintJobs": stuck_jobs,
        "issueCount": issue_count,
        "clean": clean,
        "summary": summary,
        "guidance": guidance,
    })
}

pub fn peripherals(_: &Args) -> Result<Value, String> {
    let ps = "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); \
        $prob=@(); \
        try { \
            $devs=Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.Status -ne 'OK' -and $_.ConfigManagerErrorCode -ne 0 } | Select-Object -First 20; \
            foreach($d in @($devs)){ if($null -eq $d){continue}; $prob += @{name=[string]$d.FriendlyName;class=[string]$d.Class;status=[string]$d.Status;errorCode=[int]$d.ConfigManagerErrorCode} } \
        } catch {}; \
        $aud=@(); \
        try { \
            $sd=Get-CimInstance Win32_SoundDevice -ErrorAction SilentlyContinue; \
            foreach($s in @($sd)){ if($null -eq $s){continue}; $aud += @{name=[string]$s.Name;manufacturer=[string]$s.Manufacturer;status=[string]$s.Status} } \
        } catch {}; \
        $prt=@(); $jobs=@(); \
        try { \
            $psList=Get-Printer -ErrorAction SilentlyContinue; \
            foreach($p in @($psList)){ \
                if($null -eq $p){continue}; \
                $prt += @{name=[string]$p.Name;status=[string]$p.PrinterStatus;port=[string]$p.PortName}; \
                try { \
                    $pj=Get-PrintJob -PrinterName $p.Name -ErrorAction SilentlyContinue; \
                    foreach($j in @($pj)){ if($null -eq $j){continue}; $jobs += @{printer=[string]$p.Name;jobStatus=[string]$j.JobStatus} } \
                } catch {} \
            } \
        } catch {}; \
        @{problemDevices=$prob;audioDevices=$aud;printers=$prt;printJobs=$jobs} | ConvertTo-Json -Compress -Depth 4";

    let raw = run_ps_inline(ps)?;
    let arr = |key: &str| -> Vec<Value> {
        match raw.get(key) {
            Some(Value::Array(v)) => v.clone(),
            Some(v) if v.is_object() => vec![v.clone()],
            _ => vec![],
        }
    };
    Ok(evaluate_peripherals(
        &arr("problemDevices"),
        &arr("audioDevices"),
        &arr("printers"),
        &arr("printJobs"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 五项卡顿硬阈值判定准确() {
        let bad = json!({
            "memTotalGb": 16.0,
            "memFreeGb": 1.6,
            "memFreePct": 10.0,
            "cFreeGb": 8.0,
            "cFreePct": 7.5,
            "diskRespMs": 120.0,
            "diskActivePct": 100.0,
            "cpuCurMhz": 800,
            "cpuBaseMhz": 2600,
        });
        let f = evaluate_lag_findings(&bad);
        assert_eq!(f.len(), 5);

        let good = json!({
            "memTotalGb": 16.0,
            "memFreeGb": 6.4,
            "memFreePct": 40.0,
            "cFreeGb": 80.0,
            "cFreePct": 35.0,
            "diskRespMs": 3.2,
            "diskActivePct": 8.0,
            "cpuCurMhz": 2500,
            "cpuBaseMhz": 2600,
        });
        assert!(evaluate_lag_findings(&good).is_empty());
    }

    #[test]
    fn 硬盘健康评估分级正确() {
        let healthy = evaluate_disk_health(&[json!({
            "name": "WD SN560", "mediaType": "SSD", "busType": "NVMe",
            "health": "Healthy", "status": "OK", "sizeBytes": 1024_i64,
            "temperatureC": 42, "wearPct": 8, "readErrors": 0
        })]);
        assert_eq!(healthy["overall"], "ok");

        let worn = evaluate_disk_health(&[json!({
            "name": "Old SSD", "mediaType": "SSD", "busType": "SATA",
            "health": "Warning", "status": "OK", "sizeBytes": 512_i64,
            "temperatureC": 72, "wearPct": 80, "readErrors": 0
        })]);
        assert_eq!(worn["overall"], "warn");

        let bad = evaluate_disk_health(&[json!({
            "name": "Failing HDD", "mediaType": "HDD", "busType": "SATA",
            "health": "Unhealthy", "status": "Degraded", "sizeBytes": 512_i64,
            "temperatureC": 45, "wearPct": null, "readErrors": 3
        })]);
        assert_eq!(bad["overall"], "danger");
    }

    #[test]
    fn 电池健康评估覆盖台式机与笔记本多档() {
        let desktop = evaluate_battery(&json!({"present": false}));
        assert_eq!(desktop["isDesktop"], true);

        let good = evaluate_battery(&json!({
            "present": true, "name": "BAT0", "chargePct": 85, "batteryStatus": 2,
            "designMwh": 80000, "fullMwh": 72000, "cycleCount": 60
        }));
        assert_eq!(good["grade"], "good");
        assert_eq!(good["healthPct"], 90.0);
        assert_eq!(good["wearPct"], 10.0);

        let worn = evaluate_battery(&json!({
            "present": true, "name": "BAT0", "chargePct": 50, "batteryStatus": 1,
            "designMwh": 60000, "fullMwh": 30000, "cycleCount": 520
        }));
        assert_eq!(worn["grade"], "worn");
        assert_eq!(worn["healthPct"], 50.0);

        let partial = evaluate_battery(&json!({
            "present": true, "name": "R220358", "chargePct": 80, "batteryStatus": 2,
            "designMwh": null, "fullMwh": 68004, "cycleCount": 0
        }));
        assert_eq!(partial["grade"], "partial");
        assert_eq!(partial["isDesktop"], false);
    }

    #[test]
    fn 外设体检典型命中黄叹号与hdmi抢声音与打印机脱机() {
        let out = evaluate_peripherals(
            &[json!({"name": "Unknown USB Device", "class": "USB", "status": "Error", "errorCode": 43})],
            &[
                json!({"name": "NVIDIA High Definition Audio", "status": "OK"}),
                json!({"name": "Realtek(R) Audio", "status": "OK"}),
            ],
            &[
                json!({"name": "Microsoft Print to PDF", "status": "Normal", "port": "PORTPROMPT:"}),
                json!({"name": "HP LaserJet Pro", "status": "Offline", "port": "USB001"}),
            ],
            &[json!({"printer": "HP LaserJet Pro", "jobStatus": "Error, Printing"})],
        );
        assert_eq!(out["problemCount"], 1);
        assert_eq!(out["hdmiAudioWarning"], true);
        assert_eq!(out["offlinePrinters"].as_array().unwrap().len(), 1);
        assert_eq!(out["stuckPrintJobs"].as_array().unwrap().len(), 1);
        assert_eq!(out["issueCount"], 3);
        assert_eq!(out["clean"], false);
    }

    #[test]
    fn 外设体检空数据降级与脏字段边界() {
        let empty = evaluate_peripherals(&[], &[], &[], &[]);
        assert_eq!(empty["clean"], true);
        assert_eq!(empty["issueCount"], 0);
        assert_eq!(empty["hdmiAudioWarning"], false);

        let dirty = evaluate_peripherals(
            &[json!({}), json!({"name": "OKDev", "errorCode": 0}), json!({"name": "", "errorCode": 28})],
            &[json!({}), json!({"name": 123, "status": null})],
            &[json!({}), json!({"name": "   ", "status": "Offline"})],
            &[json!({}), json!({"printer": "", "jobStatus": "Error"})],
        );
        assert_eq!(dirty["clean"], true);
        assert_eq!(dirty["problemCount"], 0);
        assert_eq!(dirty["audioDevices"].as_array().unwrap().len(), 0);
        assert_eq!(dirty["printers"].as_array().unwrap().len(), 0);
    }
}
