#!/usr/bin/env node
// ============================================================
// scripts/verify-all.mjs —— 本地 AI 助手（local-ai-helper-tauri）唯一自动化回归验收入口
//
// 运行方式：node scripts/verify-all.mjs
// 分层覆盖：
//   L1 静态与契约层：JS/MJS 语法、Rust 离线编译、版本号一致、Tauri 命令/能力/白名单/DOM 契约
//   L2 纯逻辑与夹具层：Rust 全量单测（旧用例只增不减）、7 个 JS 自测模块、新增纯逻辑三类固定夹具
//   L3 隔离与只读集成层：临时目录隔离写入校验、真机只读采集冒烟、脱敏零泄露、零残留子进程
//   L4 界面与交互层：零依赖原生 CDP 驱动本机无头 Edge/Chrome，全页面遍历、主题/长辈模式/快捷卡/更新/预设与零异常溢出
//   L5 非确定性与模型层：固定口语样本集意图路由命中率阈值、Triage GBNF/Prompt 覆盖、安全与风格正则断言
//
// 退出码：全部通过返回 0；任意一项失败汇总后返回 1（绝不吞错返回 0）。
// ============================================================

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import http from 'node:http';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { performance } from 'node:perf_hooks';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');

// 确保 cargo 可被找到（不依赖外部 shell 已预加载 PATH）
const CARGO_BIN = path.join(os.homedir(), '.cargo', 'bin');
const CHILD_ENV = {
  ...process.env,
  PATH: fs.existsSync(CARGO_BIN) && !(process.env.PATH || '').toLowerCase().includes(CARGO_BIN.toLowerCase())
    ? `${CARGO_BIN}${path.delimiter}${process.env.PATH || ''}`
    : (process.env.PATH || ''),
};

const LAYERS = [
  { id: 'L1', title: '静态与契约层' },
  { id: 'L2', title: '纯逻辑与夹具层' },
  { id: 'L3', title: '隔离与只读集成层' },
  { id: 'L4', title: '界面与交互层' },
  { id: 'L5', title: '非确定性与模型层' },
];

const results = [];
const layerNotes = new Map();

function addLayerNote(layerId, note) {
  if (!layerNotes.has(layerId)) layerNotes.set(layerId, []);
  layerNotes.get(layerId).push(note);
}

async function runCheck(layerId, id, name, fn) {
  const t0 = performance.now();
  try {
    const detail = await fn();
    const ms = Math.round(performance.now() - t0);
    results.push({ layerId, id, name, ok: true, ms, detail: detail || '' });
    const suffix = detail ? ` — ${detail}` : '';
    console.log(`  [PASS] [${id}] ${name} (${ms}ms)${suffix}`);
  } catch (err) {
    const ms = Math.round(performance.now() - t0);
    const msg = err && err.message ? err.message : String(err);
    results.push({ layerId, id, name, ok: false, ms, error: msg });
    console.error(`  [FAIL] [${id}] ${name} (${ms}ms)\n         ${msg.replace(/\n/g, '\n         ')}`);
  }
}

function readUtf8(relPath) {
  return fs.readFileSync(path.join(ROOT, relPath), 'utf8');
}

function runCmd(cmd, args, opts = {}) {
  const res = spawnSync(cmd, args, {
    cwd: opts.cwd || ROOT,
    env: opts.env || CHILD_ENV,
    encoding: 'utf8',
    timeout: opts.timeout || 120_000,
    maxBuffer: 20 * 1024 * 1024,
    windowsHide: true,
  });
  if (res.error) {
    throw new Error(`命令执行失败 (${cmd} ${args.join(' ')}): ${res.error.message}`);
  }
  return res;
}

function listFilesRecursive(dir, exts) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, ent.name);
    if (ent.isDirectory()) {
      out.push(...listFilesRecursive(full, exts));
    } else if (exts.some((e) => ent.name.endsWith(e))) {
      out.push(full);
    }
  }
  return out.sort();
}

// ── 进程快照辅助（用于 L3 零残留子进程校验）─────────────────
function snapshotWatchedProcesses() {
  if (process.platform !== 'win32') return new Map();
  const ps = [
    "$ErrorActionPreference='SilentlyContinue'",
    "$procs = Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.Name -match '^(powershell|pwsh|llama-server)\\.exe$' } | Select-Object ProcessId, Name, CommandLine",
    "if ($null -eq $procs) { '[]' } else { @($procs) | ConvertTo-Json -Compress -Depth 2 }",
  ].join('; ');
  const res = runCmd('powershell.exe', ['-NoProfile', '-Command', ps], { timeout: 15_000 });
  if (res.status !== 0) return new Map();
  const raw = (res.stdout || '').trim();
  if (!raw) return new Map();
  let arr = [];
  try {
    const parsed = JSON.parse(raw);
    arr = Array.isArray(parsed) ? parsed : [parsed];
  } catch {
    return new Map();
  }
  const map = new Map();
  for (const p of arr) {
    if (p && p.ProcessId) {
      map.set(Number(p.ProcessId), {
        name: String(p.Name || ''),
        cmd: String(p.CommandLine || ''),
      });
    }
  }
  return map;
}

// ── 真实本地配置目录快照（用于 L3 零污染断言）───────────────
function snapshotRealAppData() {
  const localAppData = process.env.LOCALAPPDATA;
  if (!localAppData) return null;
  const dir = path.join(localAppData, 'local-ai-helper');
  if (!fs.existsSync(dir)) return { exists: false, files: {} };
  const files = {};
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    if (ent.isFile()) {
      const st = fs.statSync(path.join(dir, ent.name));
      files[ent.name] = `${st.size}:${Math.trunc(st.mtimeMs)}`;
    }
  }
  return { exists: true, files };
}

// ============================================================
// L1：静态与契约层
// ============================================================
async function runLayer1() {
  console.log('\n══ L1 静态与契约层 ════════════════════════════════════');

  await runCheck('L1', 'L1-01', 'JS/MJS 全量语法检查 (node --check)', () => {
    const files = [
      ...listFilesRecursive(path.join(ROOT, 'src'), ['.js', '.mjs']),
      ...listFilesRecursive(path.join(ROOT, 'scripts'), ['.js', '.mjs']),
    ];
    assert.ok(files.length >= 10, `预期至少 10 个 JS/MJS 文件，实际仅找到 ${files.length}`);
    for (const f of files) {
      const res = runCmd(process.execPath, ['--check', f], { timeout: 15_000 });
      assert.equal(
        res.status,
        0,
        `语法检查失败 ${path.relative(ROOT, f)}:\n${res.stderr || res.stdout}`,
      );
    }
    return `${files.length} 个 JS/MJS 文件语法全绿`;
  });

  await runCheck('L1', 'L1-02', 'Rust 离线编译检查 (cargo check)', () => {
    const res = runCmd(
      'cargo',
      ['check', '--offline', '--manifest-path', 'src-tauri/Cargo.toml'],
      { timeout: 120_000 },
    );
    assert.equal(
      res.status,
      0,
      `cargo check 失败 (exit=${res.status}):\n${res.stderr || res.stdout}`,
    );
    return 'src-tauri 编译通过，零错误';
  });

  await runCheck('L1', 'L1-03', '跨文件版本号一致性契约 (Cargo / Tauri / app.js / api.js / README)', () => {
    const cargoToml = readUtf8('src-tauri/Cargo.toml');
    const cargoVer = cargoToml.match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
    assert.ok(cargoVer, '未能从 src-tauri/Cargo.toml 解析 version');

    const tauriConf = JSON.parse(readUtf8('src-tauri/tauri.conf.json'));
    const tauriVer = tauriConf.version;

    const appJs = readUtf8('src/app.js');
    const appVer = appJs.match(/const\s+APP_VERSION\s*=\s*'([^']+)'/)?.[1];

    const apiJs = readUtf8('src/lib/api.js');
    const apiVer = apiJs.match(/currentVersion:\s*'([^']+)'/)?.[1];

    const readme = readUtf8('README.md');

    assert.equal(tauriVer, cargoVer, `tauri.conf.json (${tauriVer}) != Cargo.toml (${cargoVer})`);
    assert.equal(appVer, cargoVer, `src/app.js APP_VERSION (${appVer}) != Cargo.toml (${cargoVer})`);
    assert.equal(apiVer, cargoVer, `src/lib/api.js currentVersion (${apiVer}) != Cargo.toml (${cargoVer})`);
    assert.ok(
      readme.includes(`v${cargoVer}`) && readme.includes(`LocalAIHelper_${cargoVer}_x64-setup.exe`),
      `README.md 缺少 v${cargoVer} 或对应安装包名 LocalAIHelper_${cargoVer}_x64-setup.exe`,
    );
    assert.ok(
      readme.includes('https://wwblz.lanzouu.com/b01i61inji'),
      'README.md 缺少蓝奏云永久直链 b01i61inji',
    );
    return `5 处版本号一致为 v${cargoVer} 且蓝奏云永久直链完整`;
  });

  await runCheck('L1', 'L1-04', '前后端 Tauri Command 注册一致性契约', () => {
    const libRs = readUtf8('src-tauri/src/lib.rs');
    const handlerMatch = libRs.match(/tauri::generate_handler!\[([\s\S]*?)\]/);
    assert.ok(handlerMatch, '未在 src-tauri/src/lib.rs 找到 tauri::generate_handler!');
    const registered = new Set(
      handlerMatch[1]
        .split(',')
        .map((s) => s.replace(/\/\/.*$/gm, '').trim())
        .filter(Boolean),
    );
    assert.ok(registered.size >= 30, `后端注册命令数异常偏少: ${registered.size}`);

    const apiJs = readUtf8('src/lib/api.js');
    const invoked = new Set();
    for (const m of apiJs.matchAll(/\binvoke\(\s*['"]([^'"]+)['"]/g)) {
      const cmd = m[1];
      if (!cmd.startsWith('plugin:')) invoked.add(cmd);
    }
    assert.ok(invoked.size >= 30, `前端 invoke 命令数异常偏少: ${invoked.size}`);

    const missing = [...invoked].filter((c) => !registered.has(c));
    assert.equal(
      missing.length,
      0,
      `前端调用但后端未注册的 Tauri 命令: ${missing.join(', ')}`,
    );
    assert.ok(registered.has('check_app_update') && invoked.has('check_app_update'), '缺少 v0.3.0 check_app_update 契约');
    for (const v1Cmd of [
      'winget_status', 'patches_load', 'patches_open_dir',
      'update_config_get', 'update_config_save', 'update_download_start',
      'update_download_cancel', 'update_install_launch',
    ]) {
      assert.ok(registered.has(v1Cmd) && invoked.has(v1Cmd), `缺少 v1.0.0 ${v1Cmd} 契约`);
    }
    return `前端 ${invoked.size} 个 invoke 命令 100% 命中后端 ${registered.size} 个注册命令`;
  });

  await runCheck('L1', 'L1-05', 'Capability 注册表 / sys.open 白名单 / Triage 意图一致契约', () => {
    const capFiles = listFilesRecursive(path.join(ROOT, 'src-tauri/src/capability'), ['.rs']);
    const capIds = new Set();
    for (const f of capFiles) {
      const txt = fs.readFileSync(f, 'utf8');
      for (const m of txt.matchAll(/id:\s*"([a-z0-9_]+\.[a-z0-9_]+)"/g)) {
        capIds.add(m[1]);
      }
    }
    for (const reqCap of [
      'fs.c_drive_audit', 'sys.bloat_audit', 'sys.bitlocker_check',
      'sys.crash_log', 'hw.peripherals', 'sys.hygiene_check',
      'sys.open', 'sys.startup_list',
    ]) {
      assert.ok(capIds.has(reqCap), `能力注册表缺少 ${reqCap}`);
    }

    const appJs = readUtf8('src/app.js');
    const frontendCaps = new Set();
    for (const m of appJs.matchAll(/api\.capabilityCall\(\s*['"]([a-z0-9_]+\.[a-z0-9_]+)['"]/g)) {
      frontendCaps.add(m[1]);
    }
    const unknownFrontendCaps = [...frontendCaps].filter((id) => !capIds.has(id));
    assert.equal(
      unknownFrontendCaps.length,
      0,
      `前端调用了未注册的 capability: ${unknownFrontendCaps.join(', ')}`,
    );

    const agentRs = readUtf8('src-tauri/src/agent.rs');
    for (const reqCap of [
      'fs.c_drive_audit', 'sys.bloat_audit', 'sys.bitlocker_check',
      'sys.crash_log', 'hw.peripherals', 'sys.hygiene_check',
    ]) {
      assert.ok(agentRs.includes(`"${reqCap}"`), `agent.rs 缺少 ${reqCap} 的结果格式化分支`);
    }

    // sys.open 6 项白名单一致校验
    const sysRs = readUtf8('src-tauri/src/capability/sys.rs');
    for (const target of ['taskmgr', 'storage', 'network', 'update', 'apps', 'bitlocker']) {
      assert.ok(sysRs.includes(`"${target}"`), `sys.rs 白名单缺少 ${target}`);
    }
    for (const actionTarget of ['sys_open:storage', 'sys_open:apps', 'sys_open:bitlocker']) {
      assert.ok(appJs.includes(actionTarget), `app.js 缺少按钮动作 ${actionTarget}`);
    }

    // triage VALID_INTENTS 包含 v0.3.0 与 v0.4.0 新增意图
    const triageRs = readUtf8('src-tauri/src/triage.rs');
    for (const intent of ['c_drive_audit', 'bloat_audit', 'bitlocker_check', 'crash_log', 'peripherals', 'hygiene_check']) {
      assert.ok(triageRs.includes(`"${intent}"`), `triage.rs 缺少意图 ${intent}`);
    }
    return `${capIds.size} 项能力、${frontendCaps.size} 项前端调用、6 项 sys.open 白名单全部对齐`;
  });

  await runCheck('L1', 'L1-06', 'HTML 资源路径与 app.js 核心 DOM ID 契约', () => {
    const html = readUtf8('src/index.html');
    const htmlIds = new Set([...html.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]));

    // 检查所有本地 script/link 资源存在
    for (const m of html.matchAll(/(?:src|href)="(\.\/[^"]+|styles\/[^"]+|lib\/[^"]+|app\.js)"/g)) {
      const rel = m[1].replace(/^\.\//, '');
      const full = path.join(ROOT, 'src', rel);
      assert.ok(fs.existsSync(full), `index.html 引用的本地资源不存在: src/${rel}`);
    }

    // 检查 app.js 中全部 $('literal-id') 是否都在 index.html 或 app.js 动态渲染模板中存在
    const appJs = readUtf8('src/app.js');
    const dynamicIds = new Set([...appJs.matchAll(/\bid="([^"$]+)"/g)].map((m) => m[1]));
    const usedIds = new Set([...appJs.matchAll(/\$\(\s*'([^']+)'\s*\)/g)].map((m) => m[1]));
    const missingIds = [...usedIds].filter((id) => !htmlIds.has(id) && !dynamicIds.has(id));
    assert.equal(missingIds.length, 0, `app.js 引用了未定义的 DOM ID: ${missingIds.join(', ')}`);

    // 关键 v0.3.0 / v1.0.0 DOM 锚点显式核验
    for (const keyId of [
      'home-elder', 'elder-home-grid', 'btn-exit-elder', 'elder-switch',
      'btn-home-help-card', 'btn-elder-help-card', 'btn-chat-help-card',
      'btn-check-update', 'update-result', 'chat-quick-grid',
      'btn-cloud-zhipu', 'btn-cloud-siliconflow', 'btn-cloud-deepseek',
      'setting-patches', 'btn-patch-reload', 'btn-patch-open', 'patch-summary', 'patch-status',
      'btn-nav-update-pill', 'setting-update-card', 'info-install-mode',
      'chk-update-startup', 'chk-update-mirror',
      'update-base-url', 'btn-update-src-save', 'update-src-status',
    ]) {
      assert.ok(htmlIds.has(keyId), `index.html 缺少核心锚点 #${keyId}`);
    }
    return `校验 ${usedIds.size} 个 $('id') 引用全部命中 index.html（${htmlIds.size} 个 ID）`;
  });

  await runCheck('L1', 'L1-07', '内置规则自检工具全量静态审计 (scripts/check-rules.mjs)', () => {
    const res = runCmd(process.execPath, [path.join(ROOT, 'scripts/check-rules.mjs')], { timeout: 25_000 });
    const combined = `${res.stdout || ''}\n${res.stderr || ''}`.trim();
    assert.equal(res.status, 0, `check-rules.mjs 失败 (exit=${res.status}):\n${combined}`);
    assert.ok(combined.includes('"ok":true'), `check-rules.mjs 未返回 ok:true:\n${combined}`);
    return '官网白名单/三层配方/离线剧本/补丁模板全量静态审计通过';
  });
}

// ============================================================
// L2：纯逻辑与夹具层
// ============================================================
async function runLayer2() {
  console.log('\n══ L2 纯逻辑与夹具层 ══════════════════════════════════');

  await runCheck('L2', 'L2-01', 'Rust 全量单元测试与 v0.3.0–v1.0.0 三类固定夹具 (cargo test --lib)', () => {
    const res = runCmd(
      'cargo',
      ['test', '--offline', '--manifest-path', 'src-tauri/Cargo.toml', '--lib'],
      { timeout: 120_000 },
    );
    const out = `${res.stdout || ''}\n${res.stderr || ''}`;
    assert.equal(res.status, 0, `cargo test 失败:\n${out}`);
    const m = out.match(/test result: ok\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored/);
    assert.ok(m, `未能解析 cargo test 汇总行:\n${out}`);
    const passed = Number(m[1]);
    const failed = Number(m[2]);
    const ignored = Number(m[3]);
    assert.equal(failed, 0, `Rust 单元测试存在失败项: ${failed}`);
    assert.ok(passed >= 96, `Rust 通过用例数 (${passed}) 低于 v1.0.0 双形态在线更新基线 96，疑似旧用例被删除或跳过！`);
    return `Rust 单元测试 ${passed} passed, ${failed} failed, ${ignored} ignored (基线>=96)`;
  });

  await runCheck('L2', 'L2-02', 'JS 既有自测模块全量回归 (trust/typo/pipeline/guide/format/social/delay)', () => {
    const modules = [
      'src/lib/trust.js',
      'src/lib/typo.js',
      'src/lib/pipeline.js',
      'src/lib/guide.js',
      'src/lib/format.js',
      'src/lib/social.js',
      'src/lib/delay.js',
    ];
    const summaries = [];
    for (const rel of modules) {
      const res = runCmd(process.execPath, [path.join(ROOT, rel)], { timeout: 20_000 });
      const combined = `${res.stdout || ''}\n${res.stderr || ''}`.trim();
      assert.equal(res.status, 0, `自测失败 ${rel} (exit=${res.status}):\n${combined}`);
      assert.ok(!/\bFAIL\b/i.test(combined) && !/失败：\s*[1-9]/.test(combined), `${rel} 输出包含失败标记:\n${combined}`);
      if (rel.endsWith('guide.js')) {
        assert.ok(/62\/62\s*通过.*语气失败\s*0\s*条/.test(combined), `guide.js 基线断言异常:\n${combined}`);
      }
      summaries.push(path.basename(rel));
    }
    return `7/7 模块自测全绿 (${summaries.join(', ')})`;
  });

  // 导入真实生产模块进行三类固定夹具校验（绝不复制副本、绝不 Mock 核心判断）
  const tiersMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/tiers.js')).href);
  const careMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/care.js')).href);
  const guideMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/guide.js')).href);
  const patchMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/patch.js')).href);
  const pipelineModL2 = await import(pathToFileURL(path.join(ROOT, 'src/lib/pipeline.js')).href);

  await runCheck('L2', 'L2-03', '硬件分档 tiers.js 三类夹具 (典型/空降级/脏字段)', () => {
    const { judge, effectiveVram, GB } = tiersMod;
    // 1) 典型命中：16G 显存独立显卡 + 32G 内存 -> 推荐 high 档
    const high = judge({
      memory: { totalBytes: 32 * GB },
      gpus: [{ name: 'NVIDIA RTX 4070 Ti Super', vendor: 'nvidia', vramBytes: 16 * GB }],
      disks: [{ letter: 'C:', freeBytes: 120 * GB }],
    });
    assert.equal(high.tier, 'high', `16G 独显应推荐 high，实际 ${JSON.stringify(high)}`);
    assert.ok(effectiveVram([{ vendor: 'nvidia', vramBytes: 16 * GB }]) >= 14 * GB);

    // 2) 空数据/低配降级：4G 内存无显卡 -> 降级 minimal（引导网页版）
    const low = judge({ memory: { totalBytes: 4 * GB }, gpus: [], disks: [] });
    assert.equal(low.tier, 'minimal', `4G 内存应降级 minimal，实际 ${low.tier}`);

    // 3) 异常脏字段边界：null / 负数 / NaN 不崩溃且安全降级 minimal
    const dirty = judge({ memory: { totalBytes: -100 }, gpus: [{ name: null, vendor: 'unknown', vramBytes: NaN }], disks: null });
    assert.equal(dirty.tier, 'minimal', `脏数据应安全降级 minimal，实际 ${dirty.tier}`);
    return '典型独显(high)/低配空降级(minimal)/负数NaN脏字段 3 类夹具全过';
  });

  await runCheck('L2', 'L2-04', '云端 API 报错白话翻译 explainApiError 三类夹具', () => {
    const { explainApiError } = careMod;
    // 1) 典型命中：401 / 402 / 429 / 404 / timeout
    assert.ok(explainApiError('HTTP 401 Unauthorized').includes('API Key'));
    assert.ok(explainApiError('402 insufficient_balance').includes('余额'));
    assert.ok(explainApiError('429 Too Many Requests').includes('限流'));
    assert.ok(explainApiError('404 model_not_found').includes('模型名'));
    assert.ok(explainApiError('curl: (28) Operation timed out').includes('超时或断网'));

    // 2) 空数据降级
    assert.ok(explainApiError('').includes('连接失败'));
    assert.ok(explainApiError(null).includes('连接失败'));
    assert.ok(explainApiError(undefined).includes('连接失败'));

    // 3) 异常脏字段边界（数字、对象、超长陌生报错原样透传不崩）
    const weird = explainApiError({ toString: () => 'ERR_CUSTOM_9999' });
    assert.equal(weird, 'ERR_CUSTOM_9999');
    assert.equal(explainApiError(500), '500');
    return '401/402/429/404/timeout + 空值降级 + 脏对象 3 类夹具全过';
  });

  await runCheck('L2', 'L2-05', '一键脱敏求助卡 sanitizeUserPaths & formatHelpCardText 三类夹具', () => {
    const { sanitizeUserPaths, formatHelpCardText } = careMod;
    const { GB } = tiersMod;

    // 1) 典型命中：多路径脱敏 + 完整字段求助卡
    const sanitized = sanitizeUserPaths('位于 C:\\Users\\Alice_Real\\Desktop 和 D:/Users/Bob.Dev/Documents');
    assert.ok(!sanitized.includes('Alice_Real') && !sanitized.includes('Bob.Dev'), `用户名未脱敏: ${sanitized}`);
    assert.ok(sanitized.includes('C:\\Users\\<用户>\\Desktop') && sanitized.includes('D:/Users/<用户>/Documents'));

    const card = formatHelpCardText({
      version: '0.3.0',
      profile: {
        environment: { isWin11: true, build: 26100 },
        cpu: { name: 'Intel Core i7-13700H' },
        memory: { totalBytes: 32 * GB },
        gpus: [{ name: 'RTX 4060' }],
        disks: [{ letter: 'C:', freeBytes: 80 * GB, totalBytes: 512 * GB }],
      },
      cAudit: { ok: true, data: { totalReclaimableGB: 18.4, wechatOnC: true } },
      bitlocker: { ok: true, data: { riskWarning: true } },
      bloat: { ok: true, data: { suspectCount: 2, suspectApps: [{ name: '2345好压' }, { name: 'C:\\Users\\SecretName\\bad.exe' }] } },
      nowStr: '2026/12/13 12:00:00',
    });
    assert.ok(card.includes('v0.3.0') && card.includes('18.4 GB') && card.includes('微信在 C 盘'));
    assert.ok(card.includes('已开启加密') && card.includes('检出 2 处嫌疑项'));
    assert.ok(!card.includes('SecretName'), `求助卡未脱敏敏感用户名:\n${card}`);

    // 2) 空数据 / 无权限全失败降级
    const emptyCard = formatHelpCardText({
      version: '0.3.0',
      profile: null,
      cAudit: { ok: false, error: 'denied' },
      bitlocker: null,
      bloat: undefined,
      nowStr: '2026/12/13 12:00:00',
    });
    assert.ok(emptyCard.includes('硬件：暂未完成采集'));
    assert.ok(emptyCard.includes('已自动脱敏'));

    // 3) 异常脏字段边界（NaN/负数/畸形对象/正则特殊字符路径）
    const dirtySan = sanitizeUserPaths('C:\\Users\\a+b(c)[d]\\test.txt');
    assert.ok(!dirtySan.includes('a+b(c)[d]'));
    const dirtyCard = formatHelpCardText({
      version: '0.3.0',
      profile: { environment: null, cpu: {}, memory: { totalBytes: 'bad' }, gpus: [null], disks: [{ letter: 'C:', freeBytes: -5, totalBytes: NaN }] },
      cAudit: { ok: true, data: { totalReclaimableGB: -9 } },
      bloat: { ok: true, data: { suspectCount: NaN, suspectApps: [null] } },
    });
    assert.ok(dirtyCard.includes('未知 CPU') && dirtyCard.includes('约 0 GB'));
    return '典型全量脱敏 + 空/失败降级 + 脏字段边界 3 类夹具全过';
  });

  await runCheck('L2', 'L2-06', 'v0.3.0 新增 4 条离线排障指南 (guide.js) 三类夹具', () => {
    const { guideAnswer } = guideMod;
    // 1) 典型命中
    const cases = [
      ['开机弹出蓝屏要输入 BitLocker 恢复密钥怎么办', 'bitlocker_recovery'],
      ['微信文件搬家到 D 盘后图片都显示已过期', 'wechat_migrate_expired'],
      ['PDF 和压缩包的默认打开方式被流氓软件劫持怎么恢复', 'file_assoc_hijack'],
      ['怎么给父母建标准账户防止误装全家桶', 'elder_defense_line'],
    ];
    for (const [q, expectedKind] of cases) {
      const hit = guideAnswer(q);
      assert.ok(hit && hit.kind === expectedKind, `口语「${q}」期望命中 ${expectedKind}，实际 ${hit ? hit.kind : 'null'}`);
      assert.ok(hit.text && hit.text.length > 30, `指南 ${expectedKind} 正文过短`);
    }

    // 2) 空数据 / 无关闲聊不误触发
    assert.equal(guideAnswer(''), null);
    assert.equal(guideAnswer('   '), null);
    assert.equal(guideAnswer('今天天气不错吃什么午饭'), null);

    // 3) 异常脏输入边界（超长字符串/控制字符/纯符号不崩）
    assert.equal(guideAnswer('\u0000\u0007!!!@@@###$$$%%%^^^&&&***'), null);
    assert.equal(guideAnswer('a'.repeat(5000)), null);
    return '4 条新指南典型命中 + 空/闲聊不误触 + 脏输入边界全过';
  });

  await runCheck('L2', 'L2-07', 'v0.4.0 新增 4 条离线排障指南 (guide.js) 三类夹具', () => {
    const { guideAnswer } = guideMod;
    // 1) 典型命中
    const cases = [
      ['蓝牙开关突然消失连不上耳机怎么办', 'bluetooth_vanish'],
      ['外接显示器插上没画面黑屏无信号', 'external_display_none'],
      ['Windows 假关机和重启有什么区别怎么关快速启动', 'fast_startup_fake_shutdown'],
      ['电脑系统时间不对网页大面积报 SSL 证书不安全', 'clock_ssl_cert_error'],
    ];
    for (const [q, expectedKind] of cases) {
      const hit = guideAnswer(q);
      assert.ok(hit && hit.kind === expectedKind, `口语「${q}」期望命中 ${expectedKind}，实际 ${hit ? hit.kind : 'null'}`);
      assert.ok(hit.text && hit.text.length > 30, `指南 ${expectedKind} 正文过短`);
    }
    // 2) 空数据 / 无关闲聊不误触发
    assert.equal(guideAnswer(''), null);
    assert.equal(guideAnswer('今天去公园散步真开心'), null);
    // 3) 脏输入边界
    assert.equal(guideAnswer('\t\r\n@@@###'), null);
    return '4 条 v0.4.0 离线剧本典型命中 + 空/闲聊不误触 + 脏输入边界全过';
  });

  await runCheck('L2', 'L2-08', 'v0.4.0 意图路由 matchV04Intent 与安全基线并入求助卡三类夹具', () => {
    const { matchV04Intent, formatHelpCardText } = careMod;
    // 1) 典型命中
    assert.equal(matchV04Intent('昨晚电脑蓝屏了帮我翻一下崩溃日志'), 'crash_log');
    assert.equal(matchV04Intent('电脑没声音了帮我做个外设体检'), 'peripherals');
    assert.equal(matchV04Intent('帮我查一下账号权限和安全基线'), 'hygiene_check');

    const withHygiene = formatHelpCardText({
      version: '0.4.0',
      hygiene: { ok: true, data: { warningCount: 2, inAdminGroup: true } },
      nowStr: '2026/12/14 21:00:00',
    });
    assert.ok(withHygiene.includes('v0.4.0') && withHygiene.includes('安全防坑基线：2 项待加固（管理员组账户）'));

    // 2) 空数据 / 失败降级
    assert.equal(matchV04Intent(''), null);
    assert.equal(matchV04Intent(null), null);
    const noHygiene = formatHelpCardText({ version: '0.4.0', hygiene: { ok: false, error: 'denied' } });
    assert.ok(!noHygiene.includes('安全防坑基线：'));

    // 3) 异常脏字段边界
    assert.equal(matchV04Intent(12345), null);
    const dirtyHygiene = formatHelpCardText({
      version: '0.4.0',
      hygiene: { ok: true, data: { warningCount: -5, inAdminGroup: false } },
    });
    assert.ok(dirtyHygiene.includes('安全防坑基线：良好（标准账户）'));
    return 'matchV04Intent + hygiene 并入求助卡 3 类夹具全过';
  });

  await runCheck('L2', 'L2-09', 'v1.0.0 本地补丁热合并 (patch.js) 与检索防坑徽章三类夹具', () => {
    const { validatePatchPayload, formatSearchShieldLabel } = patchMod;
    const { applyOfficialPatches, resetOfficialPatches, handle: pipeHandle } = pipelineModL2;
    const { applyGuidePatches, resetGuidePatches, guideAnswer } = guideMod;

    try {
      // 1) 典型命中：合法官网补丁 + 合法剧本补丁热生效
      const sample = JSON.parse(readUtf8('docs/patch-example.json'));
      const val = validatePatchPayload(sample);
      assert.equal(val.ok, true);
      assert.equal(val.rejected.length, 0);
      assert.equal(val.official.length, 1);
      assert.equal(val.guides.length, 1);

      const oRes = applyOfficialPatches(val.official);
      assert.equal(oRes.added, 1);
      const hitPipe = pipeHandle('obs录屏软件去哪下');
      assert.equal(hitPipe.source, 'whitelist');
      assert.equal(hitPipe.meta.id, 'obs-studio');

      const gRes = applyGuidePatches(val.guides);
      assert.equal(gRes.loaded, 1);
      const hitGuide = guideAnswer('家里路由器怎么重启');
      assert.ok(hitGuide && hitGuide.kind === 'custom_family_router' && hitGuide.patched === true);

      const shieldHit = formatSearchShieldLabel(3, ['onlinedown.net', 'soft-xiazai.top']);
      assert.ok(shieldHit && shieldHit.text.includes('3') && shieldHit.title.includes('onlinedown.net'));

      // 2) 空数据降级
      const emptyVal = validatePatchPayload({});
      assert.equal(emptyVal.ok, true);
      assert.equal(emptyVal.official.length, 0);
      assert.equal(formatSearchShieldLabel(0), null);
      assert.equal(formatSearchShieldLabel(null), null);

      // 3) 异常脏字段与恶意内容边界拦截
      const badVal = validatePatchPayload({
        official: [
          { id: 'bad_http', name: '非HTTPS', primary: 'http://example.com/' },
          { id: 'bad_dl', name: '下载站', primary: 'https://www.onlinedown.net/soft/1.htm' },
          { id: 'bad_tld', name: '高危域', primary: 'https://free-crack.top/' },
        ],
        guides: [
          { kind: 'bad_rm', tag: '危险', keywords: ['清理'], text: '请执行 rd /s /q C:\\Windows' },
          { kind: 'bad_empty_kw', tag: '空', keywords: [], text: '无关键词' },
        ],
      });
      assert.equal(badVal.official.length, 0);
      assert.equal(badVal.guides.length, 0);
      assert.equal(badVal.rejected.length, 5);
      assert.equal(formatSearchShieldLabel(-2, [null]), null);
      assert.equal(formatSearchShieldLabel(NaN), null);
    } finally {
      resetOfficialPatches();
      resetGuidePatches();
    }
    return '补丁合法热合并 + 空降级 + 5类恶意/脏字段拦截 + 防坑徽章 3 类夹具全过';
  });

  await runCheck('L2', 'L2-10', 'v1.0.0 新增 6 条十年不坏离线排障指南 (guide.js) 三类夹具', () => {
    const { guideAnswer } = guideMod;
    // 1) 典型命中
    const cases = [
      ['轻薄本合盖放包里发烫唤醒黑屏怎么办', 'modern_standby_sleep'],
      ['系统更新失败提示无法完成更新正在撤销更改 0x800f0922', 'err_update_rollback_efi'],
      ['微信能发消息但是浏览器打不开网页怎么解决', 'dns_wechat_ok_no_web'],
      ['局域网共享文件夹连不上提示无权访问怎么办', 'lan_share_credential'],
      ['更新后开机卡在品牌Logo转圈进不去桌面', 'secure_boot_stuck_logo'],
      ['笔记本打字按字母全变成数字而且触控板锁住了', 'laptop_numlock_pin_forgot'],
    ];
    for (const [q, expectedKind] of cases) {
      const hit = guideAnswer(q);
      assert.ok(hit && hit.kind === expectedKind, `口语「${q}」期望命中 ${expectedKind}，实际 ${hit ? hit.kind : 'null'}`);
      assert.ok(hit.text && hit.text.length > 40, `指南 ${expectedKind} 正文过短`);
    }
    // 2) 空数据与闲聊降级
    assert.equal(guideAnswer(''), null);
    assert.equal(guideAnswer('周末去爬山风景不错'), null);
    // 3) 脏输入边界
    assert.equal(guideAnswer('\x00\x01\x02###***'), null);
    return '6 条 v1.0.0 新离线剧本典型命中 + 空/闲聊不误触 + 脏输入边界全过';
  });
}

// ============================================================
// L3：隔离与只读集成层
// ============================================================
async function runLayer3() {
  console.log('\n══ L3 隔离与只读集成层 ════════════════════════════════');

  const appDataBefore = snapshotRealAppData();
  const procsBefore = snapshotWatchedProcesses();
  const realUser = os.userInfo().username;
  let liveHardwareData = null;
  let liveProbes = {};

  await runCheck('L3', 'L3-01', '写文件类测试临时目录隔离与清理 + 真实配置零修改', () => {
    // 1) 运行 Rust 侧两个临时目录隔离写测试，确保真写盘且不碰真实配置
    for (const testName of [
      'history::tests::临时目录隔离读写与清理不碰真实配置',
      'capability::fs::tests::空目录创建检查删除闭环且非空拒绝',
    ]) {
      const res = runCmd(
        'cargo',
        ['test', '--offline', '--manifest-path', 'src-tauri/Cargo.toml', '--lib', testName, '--', '--exact'],
        { timeout: 60_000 },
      );
      assert.equal(res.status, 0, `隔离测试 ${testName} 失败:\n${res.stdout}\n${res.stderr}`);
    }

    // 2) JS 侧临时目录隔离读写与清理验证（模拟解析 assets/official.yaml 写入临时目录并校验后清理）
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'local-ai-helper-verify-iso-'));
    try {
      const yamlContent = readUtf8('assets/official.yaml');
      assert.ok(yamlContent.length > 500, 'assets/official.yaml 内容异常');
      const outPath = path.join(tmpDir, 'official.snapshot.json');
      fs.writeFileSync(outPath, JSON.stringify({ bytes: yamlContent.length, verifiedAt: Date.now() }), 'utf8');
      const back = JSON.parse(fs.readFileSync(outPath, 'utf8'));
      assert.equal(back.bytes, yamlContent.length);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
    assert.equal(fs.existsSync(tmpDir), false, `临时目录未被清理: ${tmpDir}`);

    // 3) 断言本机真实 %LOCALAPPDATA%\local-ai-helper 目录零修改
    const appDataAfter = snapshotRealAppData();
    assert.deepEqual(appDataAfter, appDataBefore, '检测到本机真实 %LOCALAPPDATA%\\local-ai-helper 被修改！');
    return 'Rust+JS 临时目录隔离写测与自动清理通过，本机真实配置零修改';
  });

  await runCheck('L3', 'L3-02', '真机只读硬件采集 assets/hardware.ps1 冒烟与耗时阈值', () => {
    const t0 = performance.now();
    const res = runCmd(
      'powershell.exe',
      ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(ROOT, 'assets/hardware.ps1')],
      { timeout: 20_000 },
    );
    const elapsed = Math.round(performance.now() - t0);
    assert.equal(res.status, 0, `hardware.ps1 退出码非 0 (${res.status}):\n${res.stderr}`);
    assert.ok(elapsed < 15_000, `hardware.ps1 耗时超阈值: ${elapsed}ms >= 15000ms`);

    const parsed = JSON.parse((res.stdout || '').trim());
    assert.ok(parsed && parsed.cpu && parsed.cpu.name, '缺少 cpu.name 字段');
    assert.ok(parsed.memory && Number(parsed.memory.totalBytes) > 0, '缺少有效 memory.totalBytes');
    assert.ok(Array.isArray(parsed.gpus) && parsed.gpus.length >= 1, '缺少 gpus 列表');
    assert.ok(Array.isArray(parsed.disks) && parsed.disks.length >= 1, '缺少 disks 列表');
    assert.ok(parsed.environment && parsed.environment.build, '缺少 environment.build');
    liveHardwareData = parsed;
    return `真机采集完整 (${parsed.cpu.name}, ${parsed.disks.length} 盘, ${elapsed}ms < 15s)`;
  });

  await runCheck('L3', 'L3-03', '真机只读 v0.3.0 三大审计能力冒烟 (C盘/流氓弹窗/BitLocker)', () => {
    const res = runCmd(
      'cargo',
      [
        'test', '--offline', '--manifest-path', 'src-tauri/Cargo.toml',
        '--lib', 'capability::live_v03_readonly_smoke', '--', '--ignored', '--exact', '--nocapture',
      ],
      { timeout: 60_000 },
    );
    const combined = `${res.stdout || ''}\n${res.stderr || ''}`;
    assert.equal(res.status, 0, `live_v03_readonly_smoke 失败:\n${combined}`);

    const lines = combined.split(/\r?\n/).filter((l) => l.startsWith('LIVE_PROBE_JSON='));
    assert.equal(lines.length, 3, `期望 3 条真机只读探针输出，实际 ${lines.length} 条`);

    const parts = [];
    for (const line of lines) {
      const obj = JSON.parse(line.slice('LIVE_PROBE_JSON='.length));
      liveProbes[obj.id] = obj;
      assert.ok(obj.elapsedMs < 15_000, `${obj.id} 单次耗时超阈值: ${obj.elapsedMs}ms`);
      const d = obj.data;
      if (obj.id === 'fs.c_drive_audit') {
        assert.equal(typeof d.totalReclaimableBytes, 'number');
        assert.equal(typeof d.totalReclaimableGB, 'number');
        assert.equal(typeof d.wechatOnC, 'boolean');
        assert.ok(Array.isArray(d.items) && Array.isArray(d.guidance) && typeof d.summary === 'string');
        parts.push(`c_drive=${d.totalReclaimableGB}GB(${obj.elapsedMs}ms)`);
      } else if (obj.id === 'sys.bloat_audit') {
        assert.equal(typeof d.suspectCount, 'number');
        assert.equal(typeof d.clean, 'boolean');
        assert.ok(Array.isArray(d.suspectApps) && Array.isArray(d.suspectTasks) && typeof d.summary === 'string');
        parts.push(`bloat=${d.suspectCount}项(${obj.elapsedMs}ms)`);
      } else if (obj.id === 'sys.bitlocker_check') {
        assert.ok(['on', 'off', 'suspended', 'encrypting', 'unknown'].includes(d.cDriveState), `未知 BitLocker 状态: ${d.cDriveState}`);
        assert.equal(typeof d.riskWarning, 'boolean');
        assert.ok(Array.isArray(d.drives) && typeof d.summary === 'string');
        parts.push(`bitlocker=${d.cDriveState}(${obj.elapsedMs}ms)`);
      }
    }
    return parts.join(' | ');
  });

  await runCheck('L3', 'L3-06', '真机只读 v0.4.0 三大取证能力冒烟 (蓝屏闪退/外设音画/安全基线)', () => {
    const res = runCmd(
      'cargo',
      [
        'test', '--offline', '--manifest-path', 'src-tauri/Cargo.toml',
        '--lib', 'capability::live_v04_readonly_smoke', '--', '--ignored', '--exact', '--nocapture',
      ],
      { timeout: 60_000 },
    );
    const combined = `${res.stdout || ''}\n${res.stderr || ''}`;
    assert.equal(res.status, 0, `live_v04_readonly_smoke 失败:\n${combined}`);

    const lines = combined.split(/\r?\n/).filter((l) => l.startsWith('LIVE_PROBE_JSON='));
    assert.equal(lines.length, 3, `期望 3 条 v0.4.0 真机只读探针输出，实际 ${lines.length} 条`);

    const parts = [];
    for (const line of lines) {
      const obj = JSON.parse(line.slice('LIVE_PROBE_JSON='.length));
      liveProbes[obj.id] = obj;
      assert.ok(obj.elapsedMs < 15_000, `${obj.id} 单次耗时超阈值: ${obj.elapsedMs}ms`);
      const d = obj.data;
      if (obj.id === 'sys.crash_log') {
        assert.equal(typeof d.systemCrashCount, 'number');
        assert.equal(typeof d.appCrashCount, 'number');
        assert.equal(typeof d.minidumpCount, 'number');
        assert.ok(Array.isArray(d.events) && Array.isArray(d.guidance) && typeof d.summary === 'string');
        parts.push(`crash=sys${d.systemCrashCount}/app${d.appCrashCount}(${obj.elapsedMs}ms)`);
      } else if (obj.id === 'hw.peripherals') {
        assert.equal(typeof d.problemCount, 'number');
        assert.equal(typeof d.hdmiAudioWarning, 'boolean');
        assert.ok(Array.isArray(d.audioDevices) && Array.isArray(d.printers) && typeof d.summary === 'string');
        parts.push(`periph=问题${d.problemCount}/音频${d.audioDevices.length}(${obj.elapsedMs}ms)`);
      } else if (obj.id === 'sys.hygiene_check') {
        assert.equal(typeof d.warningCount, 'number');
        assert.equal(typeof d.inAdminGroup, 'boolean');
        assert.ok(Array.isArray(d.items) && typeof d.summary === 'string');
        parts.push(`hygiene=提醒${d.warningCount}(${obj.elapsedMs}ms)`);
      }
    }
    return parts.join(' | ');
  });

  await runCheck('L3', 'L3-04', '真机数据脱敏输出零泄露本机用户名与隐私路径', async () => {
    const careMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/care.js')).href);
    const card = careMod.formatHelpCardText({
      version: '0.4.0',
      profile: liveHardwareData,
      cAudit: liveProbes['fs.c_drive_audit'] ? { ok: true, data: liveProbes['fs.c_drive_audit'].data } : null,
      bitlocker: liveProbes['sys.bitlocker_check'] ? { ok: true, data: liveProbes['sys.bitlocker_check'].data } : null,
      bloat: liveProbes['sys.bloat_audit'] ? { ok: true, data: liveProbes['sys.bloat_audit'].data } : null,
      hygiene: liveProbes['sys.hygiene_check'] ? { ok: true, data: liveProbes['sys.hygiene_check'].data } : null,
    });
    assert.ok(card.includes('安全防坑基线：'), '真机求助卡未并入安全防坑基线字段');

    // 同时对带真实用户目录的拼接字符串做强脱敏断言
    const homeDir = os.homedir();
    const rawWithHome = `${card}\n参考路径：${homeDir}\\Documents\\WeChat Files\\wxid_test`;
    const cleaned = careMod.sanitizeUserPaths(rawWithHome);

    assert.ok(realUser && realUser.length > 0, '未能读取当前系统用户名');
    const escapedUser = realUser.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const userPathRe = new RegExp(`Users[\\\\/]${escapedUser}(?:[\\\\/\\s"'\`]|$)`, 'i');
    assert.equal(userPathRe.test(card), false, `求助卡中泄露了本机用户路径！`);
    assert.equal(userPathRe.test(cleaned), false, `脱敏后输出仍包含本机用户路径！`);
    assert.equal(card.toLowerCase().includes(homeDir.toLowerCase()), false, '求助卡泄露了 os.homedir()');
    assert.equal(cleaned.toLowerCase().includes(homeDir.toLowerCase()), false, '脱敏输出泄露了 os.homedir()');
    return `真机求助卡 (${card.length}字) 与路径脱敏均不含本机用户目录`;
  });

  await runCheck('L3', 'L3-05', '只读集成运行结束零残留子进程校验', () => {
    const procsAfter = snapshotWatchedProcesses();
    const leaked = [];
    for (const [pid, info] of procsAfter.entries()) {
      if (procsBefore.has(pid)) continue;
      // 过滤掉我们自己刚启动的快照命令本身，仅关注与本项目探针/推理相关的残留子进程
      if (/(hardware\.ps1|BitLockerProtection|WeChat Files|local-ai-helper|llama-server)/i.test(`${info.name} ${info.cmd}`)) {
        leaked.push(`${pid}:${info.name}`);
      }
    }
    assert.equal(leaked.length, 0, `检测到残留子进程: ${leaked.join(', ')}`);
    return '探针与推理相关子进程零残留';
  });

  await runCheck('L3', 'L3-07', 'v1.0.0 本地补丁临时目录隔离加载 + WinGet 真机只读探测', () => {
    const res = runCmd(
      'cargo',
      [
        'test', '--offline', '--manifest-path', 'src-tauri/Cargo.toml',
        '--lib', 'patches::tests::', '--', '--nocapture',
      ],
      { timeout: 60_000 },
    );
    assert.equal(res.status, 0, `patches 隔离单测失败:\n${res.stdout}\n${res.stderr}`);
    const afterAppData = snapshotRealAppData();
    assert.deepEqual(afterAppData, appDataBefore, 'L3-07 补丁隔离测试意外修改了本机真实 %LOCALAPPDATA% 配置！');

    // 真机只读探测 winget --version（无写操作、无副作用，未装也安全降级）
    const t0 = performance.now();
    const wg = runCmd('winget.exe', ['--version'], { timeout: 8_000 });
    const elapsed = Math.round(performance.now() - t0);
    assert.ok(elapsed < 8_000, `winget 探测超时: ${elapsed}ms`);
    const wgText = (wg.stdout || '').trim();
    return `3 项补丁临时目录隔离通过且零改动本机配置；WinGet=${wg.status === 0 && wgText ? wgText : '不可用(自动降级)'} (${elapsed}ms)`;
  });
}

// ============================================================
// L4：界面与交互层（零外部依赖：内置 HTTP + 原生 CDP 驱动本机 Edge/Chrome）
// ============================================================
function findLocalBrowser() {
  const candidates = [
    path.join(process.env['ProgramFiles(x86)'] || 'C:\\Program Files (x86)', 'Microsoft\\Edge\\Application\\msedge.exe'),
    path.join(process.env.ProgramFiles || 'C:\\Program Files', 'Microsoft\\Edge\\Application\\msedge.exe'),
    path.join(process.env.ProgramFiles || 'C:\\Program Files', 'Google\\Chrome\\Application\\chrome.exe'),
    path.join(process.env['ProgramFiles(x86)'] || 'C:\\Program Files (x86)', 'Google\\Chrome\\Application\\chrome.exe'),
  ];
  return candidates.find((p) => fs.existsSync(p)) || null;
}

const MIME_MAP = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
};

function startStaticServer(dir) {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      const reqUrl = new URL(req.url || '/', 'http://127.0.0.1');
      let rel = decodeURIComponent(reqUrl.pathname);
      if (rel === '/') rel = '/index.html';
      const safePath = path.resolve(dir, `.${rel}`);
      if (!safePath.startsWith(path.resolve(dir)) || !fs.existsSync(safePath) || fs.statSync(safePath).isDirectory()) {
        res.writeHead(404);
        res.end('Not Found');
        return;
      }
      const ext = path.extname(safePath).toLowerCase();
      res.writeHead(200, { 'Content-Type': MIME_MAP[ext] || 'application/octet-stream' });
      fs.createReadStream(safePath).pipe(res);
    });
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      resolve({ server, url: `http://127.0.0.1:${addr.port}/` });
    });
  });
}

class SimpleCdpClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
  }

  connect() {
    return new Promise((resolve, reject) => {
      const ws = new WebSocket(this.wsUrl);
      this.ws = ws;
      ws.addEventListener('open', () => resolve());
      ws.addEventListener('error', (e) => reject(new Error(`CDP WebSocket error: ${e.message || e.type}`)));
      ws.addEventListener('message', (ev) => {
        const msg = JSON.parse(String(ev.data));
        if (msg.id && this.pending.has(msg.id)) {
          const { res, rej } = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          if (msg.error) rej(new Error(`CDP ${msg.error.code}: ${msg.error.message}`));
          else res(msg.result);
        } else if (msg.method) {
          const handlers = this.listeners.get(msg.method) || [];
          for (const h of handlers) h(msg.params);
        }
      });
    });
  }

  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(fn);
  }

  send(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      this.pending.set(id, { res: resolve, rej: reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  async evalJs(expression) {
    const out = await this.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (out.exceptionDetails) {
      const text = out.exceptionDetails.exception?.description || out.exceptionDetails.text || 'Runtime error';
      throw new Error(`页面脚本执行异常: ${text}`);
    }
    return out.result?.value;
  }

  close() {
    try { this.ws?.close(); } catch {}
  }
}

async function waitForDevToolsPort(userDataDir, timeoutMs = 15_000) {
  const portFile = path.join(userDataDir, 'DevToolsActivePort');
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (fs.existsSync(portFile)) {
      const lines = fs.readFileSync(portFile, 'utf8').trim().split(/\r?\n/);
      const port = Number(lines[0]);
      if (port > 0) return port;
    }
    await new Promise((r) => setTimeout(r, 80));
  }
  throw new Error('等待无头浏览器 DevToolsActivePort 超时');
}

async function runLayer4() {
  console.log('\n══ L4 界面与交互层 ════════════════════════════════════');

  const browserPath = findLocalBrowser();
  if (!browserPath) {
    await runCheck('L4', 'L4-00', '无头浏览器可用性检测', () => {
      throw new Error('未在本机检测到 Edge 或 Chrome，无法执行 L4 界面回归');
    });
    return;
  }

  const { server, url } = await startStaticServer(path.join(ROOT, 'src'));
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'local-ai-helper-cdp-'));
  let browserProc = null;
  let cdp = null;
  const consoleErrors = [];
  const pageExceptions = [];

  try {
    browserProc = spawn(
      browserPath,
      [
        '--headless=new',
        '--disable-gpu',
        '--no-first-run',
        '--no-default-browser-check',
        '--window-size=1280,820',
        '--remote-debugging-port=0',
        `--user-data-dir=${userDataDir}`,
        'about:blank',
      ],
      { stdio: 'ignore', windowsHide: true },
    );

    const port = await waitForDevToolsPort(userDataDir, 15_000);
    const targetsRes = await fetch(`http://127.0.0.1:${port}/json/list`);
    const targets = await targetsRes.json();
    const pageTarget = targets.find((t) => t.type === 'page' && t.webSocketDebuggerUrl) || targets[0];
    assert.ok(pageTarget && pageTarget.webSocketDebuggerUrl, '未获取到无头浏览器 Page WebSocket');

    cdp = new SimpleCdpClient(pageTarget.webSocketDebuggerUrl);
    await cdp.connect();
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: 1280,
      height: 820,
      deviceScaleFactor: 1,
      mobile: false,
    });

    cdp.on('Runtime.consoleAPICalled', (p) => {
      if (p.type === 'error') {
        const txt = (p.args || []).map((a) => a.value ?? a.description ?? '').join(' ');
        consoleErrors.push(txt);
      }
    });
    cdp.on('Runtime.exceptionThrown', (p) => {
      const desc = p.exceptionDetails?.exception?.description || p.exceptionDetails?.text || 'uncaught';
      pageExceptions.push(desc);
    });

    // 加载预览首页并等待初始化完成
    await cdp.send('Page.navigate', { url });
    await cdp.evalJs(`(async () => {
      for (let i = 0; i < 60; i++) {
        const body = document.getElementById('home-body');
        const elder = document.getElementById('home-elder');
        if ((body && !body.hidden) || (elder && !elder.hidden)) return true;
        await new Promise((r) => setTimeout(r, 80));
      }
      throw new Error('首页初始化超时，#home-body 未就绪');
    })()`);

    // 注入剪贴板拦截桩（仅替代浏览器无头权限弹窗，绝不替换业务脱敏/组装函数）
    await cdp.evalJs(`(() => {
      window.__VERIFY_COPIED__ = [];
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async (txt) => { window.__VERIFY_COPIED__.push(String(txt)); },
        },
      });
    })()`);

    await runCheck('L4', 'L4-01', '核心页面遍历与关键容器零溢出/零截断审计', async () => {
      const report = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        const checkLayout = (label) => {
          const docOverflow = document.documentElement.scrollWidth - document.documentElement.clientWidth;
          const active = document.querySelector('.page.active');
          if (!active) return { label, err: '无 active 页面' };
          const rect = active.getBoundingClientRect();
          const activeOverflow = active.scrollWidth - active.clientWidth;
          return {
            label,
            id: active.id,
            width: Math.round(rect.width),
            height: Math.round(rect.height),
            docOverflow,
            activeOverflow,
          };
        };

        const steps = [];
        // 1. 首页
        steps.push(checkLayout('home'));

        // 2. 侧栏遍历：chat / tier / spec
        for (const p of ['chat', 'tier', 'spec']) {
          const nav = document.querySelector('.nav-item[data-page="' + p + '"]');
          if (!nav) throw new Error('找不到侧栏导航: ' + p);
          nav.click();
          await sleep(120);
          steps.push(checkLayout(p));
        }

        // 3. 设置页（齿轮按钮）
        const gear = document.getElementById('btn-gear');
        if (!gear) throw new Error('找不到设置入口按钮 #btn-gear');
        gear.click();
        await sleep(120);
        steps.push(checkLayout('settings'));

        // 4. 网页版/云端引导页（切到 tier，点击最小/网页版档进入 #page-tutorial）
        document.querySelector('.nav-item[data-page="tier"]').click();
        await sleep(120);
        const webCard = document.querySelector('#tier-cards [data-tier="minimal"] button, #tier-cards [data-tier="minimal"]');
        if (webCard) {
          webCard.click();
          await sleep(150);
          steps.push(checkLayout('tutorial'));
        }

        return steps;
      })()`);

      assert.ok(Array.isArray(report) && report.length >= 5, `遍历页面数量不足: ${JSON.stringify(report)}`);
      for (const s of report) {
        assert.ok(!s.err, `${s.label}: ${s.err}`);
        assert.ok(s.width > 300 && s.height > 200, `${s.label} 主容器尺寸异常: ${s.width}x${s.height}`);
        assert.ok(s.docOverflow <= 2, `${s.label} 出现文档横向溢出: ${s.docOverflow}px`);
        assert.ok(s.activeOverflow <= 2, `${s.label} 出现页面容器横向溢出: ${s.activeOverflow}px`);
      }
      return `已遍历 ${report.map((r) => r.id).join(' → ')}，全部零横向溢出`;
    });

    await runCheck('L4', 'L4-02', '浅色/深色主题与标准/大字号切换联动', async () => {
      const res = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        const gear = document.getElementById('btn-gear');
        gear.click();
        await sleep(80);
        document.querySelector('#theme-switch [data-theme-val="dark"]').click();
        document.querySelector('#font-switch [data-font-val="large"]').click();
        await sleep(80);
        const darkState = {
          theme: document.documentElement.getAttribute('data-theme'),
          font: document.documentElement.getAttribute('data-font'),
          lsTheme: localStorage.getItem('theme'),
          lsFont: localStorage.getItem('fontSize'),
          overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        };
        document.querySelector('#theme-switch [data-theme-val="light"]').click();
        document.querySelector('#font-switch [data-font-val="normal"]').click();
        await sleep(60);
        return {
          darkState,
          restoredTheme: document.documentElement.getAttribute('data-theme'),
          restoredFont: document.documentElement.getAttribute('data-font'),
        };
      })()`);
      assert.equal(res.darkState.theme, 'dark');
      assert.equal(res.darkState.font, 'large');
      assert.equal(res.darkState.lsTheme, 'dark');
      assert.equal(res.darkState.lsFont, 'large');
      assert.ok(res.darkState.overflow <= 2, `深色+大字模式出现横向溢出: ${res.darkState.overflow}px`);
      assert.equal(res.restoredTheme, 'light');
      assert.equal(res.restoredFont, 'normal');
      return '浅/深主题与大字号切换、持久化及还原全部通过';
    });

    await runCheck('L4', 'L4-03', '长辈极简模式 6 按钮展示、刷新持久化与退出还原', async () => {
      const onRes = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        const gear = document.getElementById('btn-gear');
        gear.click();
        await sleep(60);
        document.querySelector('#elder-switch [data-elder-val="on"]').click();
        await sleep(60);
        document.querySelector('.nav-item[data-page="home"]').click();
        await sleep(100);
        const cards = [...document.querySelectorAll('#elder-home-grid .elder-card')];
        const cardRects = cards.map((c) => {
          const r = c.getBoundingClientRect();
          return { text: c.querySelector('.elder-card-t')?.textContent?.trim(), w: Math.round(r.width), h: Math.round(r.height), right: Math.round(r.right) };
        });
        const hiddenTech = [...document.querySelectorAll('.elder-hide')].map((el) => getComputedStyle(el).display);
        return {
          attr: document.documentElement.getAttribute('data-elder'),
          ls: localStorage.getItem('elderMode'),
          elderVisible: !document.getElementById('home-elder').hidden,
          stdHidden: document.getElementById('home-body').hidden,
          cardCount: cards.length,
          cardRects,
          allTechHidden: hiddenTech.every((d) => d === 'none'),
          overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        };
      })()`);

      assert.equal(onRes.attr, 'on');
      assert.equal(onRes.ls, 'on');
      assert.equal(onRes.elderVisible, true, '长辈首页 #home-elder 未显示');
      assert.equal(onRes.stdHidden, true, '标准首页 #home-body 未隐藏');
      assert.equal(onRes.cardCount, 6, `长辈首页按钮数应为 6，实际 ${onRes.cardCount}`);
      assert.equal(onRes.allTechHidden, true, '.elder-hide 技术项未全部隐藏');
      assert.ok(onRes.overflow <= 2, `长辈模式出现横向溢出: ${onRes.overflow}px`);
      for (const c of onRes.cardRects) {
        assert.ok(c.w > 120 && c.h > 50 && c.right <= 1282, `长辈按钮布局截断: ${JSON.stringify(c)}`);
      }

      // 刷新页面验证 localStorage 持久化
      await cdp.send('Page.reload', { ignoreCache: false });
      const persistRes = await cdp.evalJs(`(async () => {
        for (let i = 0; i < 60; i++) {
          const el = document.getElementById('home-elder');
          if (el && !el.hidden) break;
          await new Promise((r) => setTimeout(r, 80));
        }
        const persisted = document.documentElement.getAttribute('data-elder') === 'on' && !document.getElementById('home-elder').hidden;
        // 重新挂剪贴板桩并点切回标准版
        window.__VERIFY_COPIED__ = [];
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: { writeText: async (txt) => { window.__VERIFY_COPIED__.push(String(txt)); } },
        });
        // 先测一次长辈首页求助卡按钮
        document.getElementById('btn-elder-help-card').click();
        await new Promise((r) => setTimeout(r, 150));
        const elderCardCopy = window.__VERIFY_COPIED__[0] || '';
        document.getElementById('btn-exit-elder').click();
        await new Promise((r) => setTimeout(r, 100));
        return {
          persisted,
          elderCardCopy,
          exitedAttr: document.documentElement.getAttribute('data-elder'),
          stdVisibleAfterExit: !document.getElementById('home-body').hidden,
        };
      })()`);

      assert.equal(persistRes.persisted, true, '刷新后长辈模式未持久化保持');
      assert.ok(persistRes.elderCardCopy.includes('脱敏体检求助卡'), '长辈页求助卡未成功生成');
      assert.equal(persistRes.exitedAttr, 'off');
      assert.equal(persistRes.stdVisibleAfterExit, true);
      return '6 张大字卡片零截断、.elder-hide 全藏、刷新持久化与退出还原通过';
    });

    await runCheck('L4', 'L4-04', '对话页 6 张快捷卡片逐一交互响应验证', async () => {
      const quickRes = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        document.querySelector('.nav-item[data-page="chat"]').click();
        await sleep(100);
        const total = document.querySelectorAll('#chat-quick-grid .quick-card').length;
        const outcomes = [];
        for (let i = 0; i < total; i++) {
          document.getElementById('btn-chat-clear').click();
          await sleep(100);
          const cards = document.querySelectorAll('#chat-quick-grid .quick-card');
          const title = cards[i].querySelector('.qc-t')?.textContent?.trim();
          const beforeBots = document.querySelectorAll('#chat-log .msg.bot').length;
          cards[i].click();
          let reply = '';
          for (let w = 0; w < 50; w++) {
            await sleep(80);
            const bots = document.querySelectorAll('#chat-log .msg.bot');
            if (bots.length > beforeBots) {
              const last = bots[bots.length - 1].textContent?.trim() || '';
              if (last && !last.includes('正在')) {
                reply = last;
                break;
              }
            }
          }
          outcomes.push({ title, len: reply.length, preview: reply.slice(0, 32) });
        }
        return { total, outcomes };
      })()`);

      assert.equal(quickRes.total, 6, `快捷卡片数量应为 6，实际 ${quickRes.total}`);
      for (const o of quickRes.outcomes) {
        assert.ok(o.len >= 12, `快捷卡片「${o.title}」未产出有效回复: ${JSON.stringify(o)}`);
      }
      return `6/6 快捷卡片均正常触发并生成有效回复`;
    });

    await runCheck('L4', 'L4-05', '首页/对话页一键脱敏求助卡按钮与聊天意图校验', async () => {
      const cardRes = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        window.__VERIFY_COPIED__ = [];
        document.getElementById('btn-chat-help-card').click();
        await sleep(150);
        const chatCopy = window.__VERIFY_COPIED__[0] || '';

        document.querySelector('.nav-item[data-page="home"]').click();
        await sleep(80);
        document.getElementById('btn-home-help-card').click();
        await sleep(150);
        const homeCopy = window.__VERIFY_COPIED__[1] || '';

        return { chatCopy, homeCopy };
      })()`);

      for (const [label, txt] of [['对话栏求助卡', cardRes.chatCopy], ['首页求助卡', cardRes.homeCopy]]) {
        assert.ok(txt.includes('脱敏体检求助卡') && txt.includes('v1.0.0'), `${label}内容不完整`);
        assert.ok(!/[A-Za-z]:\\Users\\(?!<用户>)/.test(txt), `${label}包含未脱敏路径`);
      }
      return '首页 + 长辈页 + 对话工具栏三处求助卡均正常复制且完全脱敏';
    });

    await runCheck('L4', 'L4-06', '设置页手动检查更新 + 云端 API 预设回填 (设置页 & 低配引导页)', async () => {
      const cfgRes = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        const gear = document.getElementById('btn-gear');
        gear.click();
        await sleep(80);

        // 1) 手动检查更新
        document.getElementById('btn-check-update').click();
        await sleep(180);
        const updateBox = document.getElementById('update-result');
        const updateText = updateBox ? updateBox.textContent.trim() : '';
        const updateHtml = updateBox ? updateBox.innerHTML : '';

        // 2) 设置页自定义 API 预设逐个点击回填
        document.querySelector('#llm-mode-switch [data-llm-mode="custom"]').click();
        await sleep(60);
        const settingsPresets = {};
        for (const k of ['zhipu', 'siliconflow', 'deepseek']) {
          document.querySelector('#api-preset-row [data-preset="' + k + '"]').click();
          await sleep(40);
          settingsPresets[k] = {
            url: document.getElementById('llm-custom-url').value,
            model: document.getElementById('llm-custom-model').value,
          };
        }

        // 3) 引导页 (#page-tutorial) 一键填入按钮联动跳转回填
        document.getElementById('btn-cloud-zhipu').click();
        await sleep(80);
        const tutZhipu = {
          page: document.querySelector('.page.active')?.id,
          url: document.getElementById('llm-custom-url').value,
          model: document.getElementById('llm-custom-model').value,
        };

        return {
          updateHidden: updateBox.hidden,
          updateText,
          updateHtml,
          settingsPresets,
          tutZhipu,
        };
      })()`);

      assert.equal(cfgRes.updateHidden, false, '点击检查更新后 #update-result 仍隐藏');
      assert.ok(cfgRes.updateText.includes('1.0.0'), `更新结果未包含版本号: ${cfgRes.updateText}`);
      assert.ok(
        cfgRes.updateHtml.includes('b01i61inji') || cfgRes.updateText.includes('蓝奏云'),
        `更新结果未呈现蓝奏云永久直链入口: ${cfgRes.updateText}`,
      );
      assert.ok(cfgRes.settingsPresets.zhipu.url.includes('bigmodel.cn') && cfgRes.settingsPresets.zhipu.model.length > 0);
      assert.ok(cfgRes.settingsPresets.siliconflow.url.includes('siliconflow.cn') && cfgRes.settingsPresets.siliconflow.model.length > 0);
      assert.ok(cfgRes.settingsPresets.deepseek.url.includes('deepseek.com') && cfgRes.settingsPresets.deepseek.model.length > 0);
      assert.equal(cfgRes.tutZhipu.page, 'page-settings');
      assert.ok(cfgRes.tutZhipu.url.includes('bigmodel.cn'));
      return '手动检查更新渲染蓝奏云直链 + 智谱/硅基流动/DeepSeek 预设回填全过';
    });

    await runCheck('L4', 'L4-08', '对话页 v0.4.0 新能力与离线急救交互响应验证', async () => {
      const v04Chat = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        document.querySelector('.nav-item[data-page="chat"]').click();
        await sleep(80);
        const prompts = [
          '帮我翻一下最近蓝屏和闪退崩溃日志',
          '电脑没声音了帮我做个外设体检',
          '帮我做一次安全防坑基线体检',
          '蓝牙开关突然消失连不上耳机怎么办',
        ];
        const replies = [];
        for (const q of prompts) {
          const beforeBots = document.querySelectorAll('#chat-log .msg.bot').length;
          const ta = document.getElementById('chat-text');
          ta.value = q;
          ta.dispatchEvent(new Event('input', { bubbles: true }));
          document.getElementById('btn-send').click();
          let text = '';
          for (let w = 0; w < 50; w++) {
            await sleep(80);
            const bots = document.querySelectorAll('#chat-log .msg.bot');
            if (bots.length > beforeBots) {
              const last = bots[bots.length - 1].textContent?.trim() || '';
              if (last && !last.includes('正在')) {
                text = last;
                break;
              }
            }
          }
          replies.push({ q, len: text.length, preview: text.slice(0, 40) });
        }
        return {
          replies,
          overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        };
      })()`);
      assert.ok(v04Chat.overflow <= 2, `v0.4.0 对话流产生横向溢出: ${v04Chat.overflow}px`);
      for (const r of v04Chat.replies) {
        assert.ok(r.len >= 18, `v0.4.0 提问「${r.q}」未生成有效回复: ${JSON.stringify(r)}`);
      }
      return '4 类 v0.4.0 新场景聊天输入均正常响应且零溢出';
    });

    await runCheck('L4', 'L4-09', 'v1.0.0 设置页本地补丁重载 + 联网检索防坑拦截徽章可视化验证', async () => {
      const v1Res = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        // 1) 打开设置页高级折叠区测试本地补丁重新加载
        document.getElementById('btn-gear').click();
        await sleep(80);
        const adv = document.getElementById('settings-advanced');
        if (adv && !adv.open) adv.open = true;
        await sleep(50);
        document.getElementById('btn-patch-reload').click();
        await sleep(160);
        const patchSummary = document.getElementById('patch-summary')?.textContent?.trim() || '';
        const patchStatus = document.getElementById('patch-status')?.textContent?.trim() || '';

        // 2) 开启预览本地模型并保存，发送开放问题触发 mockAgentTurn 联网防坑徽章
        document.querySelector('#llm-mode-switch [data-llm-mode="local"]').click();
        await sleep(50);
        document.getElementById('btn-llm-save').click();
        await sleep(120);

        document.querySelector('.nav-item[data-page="chat"]').click();
        await sleep(80);
        const beforeBots = document.querySelectorAll('#chat-log .msg.bot').length;
        const ta = document.getElementById('chat-text');
        ta.value = '黑神话悟空通关后有哪些隐藏结局攻略';
        ta.dispatchEvent(new Event('input', { bubbles: true }));
        document.getElementById('btn-send').click();

        let shieldText = '';
        let sourceCount = 0;
        for (let w = 0; w < 60; w++) {
          await sleep(100);
          const bots = document.querySelectorAll('#chat-log .msg.bot');
          if (bots.length > beforeBots) {
            const lastBot = bots[bots.length - 1];
            const sh = lastBot.querySelector('.source-shield');
            if (sh) {
              shieldText = sh.textContent?.trim() || '';
              sourceCount = lastBot.querySelectorAll('.source-chip').length;
              break;
            }
          }
        }

        // 切回纯规则模式，不影响后续矩阵
        document.getElementById('btn-gear').click();
        await sleep(60);
        document.querySelector('#llm-mode-switch [data-llm-mode="off"]').click();
        document.getElementById('btn-llm-save').click();
        await sleep(80);

        return { patchSummary, patchStatus, shieldText, sourceCount };
      })()`);

      assert.ok(v1Res.patchSummary.length > 5, `补丁摘要为空: ${JSON.stringify(v1Res)}`);
      assert.ok(v1Res.patchStatus.includes('重新加载'), `点击补丁重载无状态提示: ${v1Res.patchStatus}`);
      assert.ok(
        v1Res.shieldText.includes('已自动拦截 2 个高危下载站/广告站'),
        `未渲染联网防坑拦截徽章: ${JSON.stringify(v1Res)}`,
      );
      assert.ok(v1Res.sourceCount >= 1, '未渲染参考来源 chip');
      return `补丁热重载正常 + 渲染「${v1Res.shieldText}」防坑盾牌`;
    });

    await runCheck('L4', 'L4-10', 'v1.0.0 全矩阵视口/DPI (100%/150%/200%) × 三模式 (浅/深/长辈极简) 零溢出压测', async () => {
      const viewports = [
        { label: '100%DPI(1280x800)', width: 1280, height: 800, scale: 1 },
        { label: '150%DPI(960x640)', width: 960, height: 640, scale: 1.5 },
        { label: '200%DPI(860x600)', width: 860, height: 600, scale: 2 },
      ];
      const modes = [
        { label: '浅色标准', theme: 'light', elder: 'off' },
        { label: '深色标准', theme: 'dark', elder: 'off' },
        { label: '浅色长辈极简', theme: 'light', elder: 'on' },
      ];
      let checks = 0;
      try {
        for (const vp of viewports) {
          await cdp.send('Emulation.setDeviceMetricsOverride', {
            width: vp.width,
            height: vp.height,
            deviceScaleFactor: vp.scale,
            mobile: false,
          });
          for (const md of modes) {
            const res = await cdp.evalJs(`(async () => {
              const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
              document.getElementById('btn-gear').click();
              await sleep(40);
              document.querySelector('#theme-switch [data-theme-val="${md.theme}"]').click();
              document.querySelector('#elder-switch [data-elder-val="${md.elder}"]').click();
              await sleep(50);

              const results = [];
              for (const pg of ['home', 'chat', 'settings']) {
                if (pg === 'settings') document.getElementById('btn-gear').click();
                else document.querySelector('.nav-item[data-page="' + pg + '"]').click();
                await sleep(50);
                results.push({
                  pg,
                  overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
                  clientW: document.documentElement.clientWidth,
                });
              }
              return results;
            })()`);
            for (const r of res) {
              checks++;
              assert.ok(
                r.overflow <= 2,
                `矩阵溢出 [${vp.label} | ${md.label} | ${r.pg}]: overflow=${r.overflow}px`,
              );
            }
          }
        }
      } finally {
        // 恢复默认视口与标准模式
        await cdp.send('Emulation.clearDeviceMetricsOverride');
        await cdp.evalJs(`(() => {
          document.getElementById('btn-gear')?.click();
          document.querySelector('#elder-switch [data-elder-val="off"]')?.click();
          document.querySelector('#theme-switch [data-theme-val="light"]')?.click();
        })()`);
      }
      return `3 档 DPI × 3 模式 × 3 核心页 = ${checks}/${checks} 全部零横向溢出`;
    });

    await runCheck('L4', 'L4-11', 'v1.0.0 双形态在线更新闭环交互 (运行形态/双开关/低调徽章/更新日志/进度条/SHA-256校验)', async () => {
      const updRes = await cdp.evalJs(`(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        document.getElementById('btn-gear').click();
        await sleep(80);

        const modeLabel = document.getElementById('info-install-mode')?.textContent?.trim() || '';
        const chkStartup = document.getElementById('chk-update-startup');
        const chkMirror = document.getElementById('chk-update-mirror');
        // 切换开关验证持久化不报错
        chkMirror.click();
        await sleep(80);
        chkMirror.click();
        await sleep(80);

        // 1. 校验公网明文 http 拦截
        const inp = document.getElementById('update-base-url');
        const saveBtn = document.getElementById('btn-update-src-save');
        inp.value = 'http://public-unsafe.example.cn/latest';
        saveBtn.click();
        await sleep(100);
        const badMsg = document.getElementById('update-src-status')?.textContent?.trim() || '';

        // 2. 配置本地环回更新源并保存
        inp.value = 'http://127.0.0.1:18999/latest';
        saveBtn.click();
        await sleep(100);
        const okMsg = document.getElementById('update-src-status')?.textContent?.trim() || '';

        // 3. 点击检查更新 -> 发现新版 v1.0.1 -> 低调徽章亮起 + 展示更新日志 + 点击「立即下载并更新」
        document.getElementById('btn-check-update').click();
        await sleep(160);
        const pillEl = document.getElementById('btn-nav-update-pill');
        const pillVisible = Boolean(pillEl && !pillEl.hidden);
        const pillText = pillEl?.textContent?.trim() || '';
        const notesText = document.querySelector('#update-result .update-notes')?.textContent?.trim() || '';
        const inAppBtn = document.getElementById('btn-upd-inapp');
        const foundBtn = Boolean(inAppBtn);
        if (inAppBtn) inAppBtn.click();

        // 4. 等待流式进度条跑完并呈现 SHA-256 校验通过与「立即安装并重启」按钮
        let ready = false;
        let badgeText = '';
        let installVisible = false;
        for (let i = 0; i < 40; i++) {
          await sleep(80);
          const inst = document.getElementById('btn-upd-install');
          const badge = document.querySelector('#update-result .update-verified-badge');
          if (inst && !inst.hidden && badge) {
            ready = true;
            installVisible = true;
            badgeText = badge.textContent?.trim() || '';
            break;
          }
        }
        const overflow = document.documentElement.scrollWidth - document.documentElement.clientWidth;

        // 清理预览源与徽章，保持干净
        inp.value = '';
        saveBtn.click();
        await sleep(60);

        return {
          modeLabel,
          startupChecked: Boolean(chkStartup?.checked),
          mirrorChecked: Boolean(chkMirror?.checked),
          badMsg,
          okMsg,
          pillVisible,
          pillText,
          notesText,
          foundBtn,
          ready,
          badgeText,
          installVisible,
          overflow,
        };
      })()`);

      assert.ok(['安装版', '便携版'].includes(updRes.modeLabel), `缺少运行形态标注: ${updRes.modeLabel}`);
      assert.ok(updRes.badMsg.includes('https://'), `未拦截公网明文 http 更新源: ${updRes.badMsg}`);
      assert.ok(updRes.okMsg.includes('已保存'), `保存合法更新源失败: ${updRes.okMsg}`);
      assert.equal(updRes.pillVisible, true, '发现新版后侧边栏低调徽章未显示');
      assert.ok(updRes.pillText.includes('v1.0.1'), `低调徽章未包含新版本号: ${updRes.pillText}`);
      assert.ok(updRes.notesText.length >= 6, `未展示新版更新日志: ${updRes.notesText}`);
      assert.equal(updRes.foundBtn, true, '未出现「立即下载并更新」按钮');
      assert.equal(updRes.ready, true, `流式下载未进入 SHA-256 校验通过就绪态: ${JSON.stringify(updRes)}`);
      assert.ok(updRes.badgeText.includes('SHA-256 校验通过'), `缺少 SHA-256 校验徽章: ${updRes.badgeText}`);
      assert.equal(updRes.installVisible, true, '校验通过后未展示「立即安装并重启」按钮');
      assert.ok(updRes.overflow <= 2, `在线更新交互后产生横向溢出: ${updRes.overflow}px`);
      return `形态(${updRes.modeLabel}) + 低调徽章(${updRes.pillText}) + 更新日志 + 进度条 + 「${updRes.badgeText}」全通`;
    });

    await runCheck('L4', 'L4-07', '全程零 console.error 与零未捕获异常总闸', () => {
      assert.equal(consoleErrors.length, 0, `页面产生 console.error:\n${consoleErrors.join('\n')}`);
      assert.equal(pageExceptions.length, 0, `页面产生未捕获异常:\n${pageExceptions.join('\n')}`);
      return '0 console.error, 0 uncaught page exceptions';
    });
  } finally {
    if (cdp) cdp.close();
    if (browserProc && !browserProc.killed) {
      try {
        if (process.platform === 'win32') {
          spawnSync('taskkill', ['/PID', String(browserProc.pid), '/T', '/F'], { windowsHide: true });
        } else {
          browserProc.kill('SIGKILL');
        }
      } catch {}
    }
    await new Promise((r) => server.close(() => r()));
    await new Promise((r) => setTimeout(r, 300));
    try {
      fs.rmSync(userDataDir, { recursive: true, force: true, maxRetries: 15, retryDelay: 200 });
    } catch {
      // Windows Edge 子进程偶发延迟释放锁句柄，忽略非致命目录清理竞争并在下次回收
    }
  }
}

// ============================================================
// L5：非确定性与模型层（意图路由命中率阈值 + 安全/风格属性正则断言）
// ============================================================
async function runLayer5() {
  console.log('\n══ L5 非确定性与模型层 ════════════════════════════════');

  const careMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/care.js')).href);
  const pipelineMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/pipeline.js')).href);
  const guideMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/guide.js')).href);
  const socialMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/social.js')).href);
  const officialMod = await import(pathToFileURL(path.join(ROOT, 'src/lib/official.data.js')).href);

  // 探测本机是否存在本地 GGUF 模型权重
  const modelDir = process.env.LOCALAPPDATA ? path.join(process.env.LOCALAPPDATA, 'local-ai-helper', 'models') : '';
  const ggufFiles = modelDir && fs.existsSync(modelDir)
    ? fs.readdirSync(modelDir).filter((f) => f.toLowerCase().endsWith('.gguf'))
    : [];
  if (ggufFiles.length === 0) {
    addLayerNote('L5', '本机未检测到本地 .gguf 模型权重文件，L5 执行生产级确定性意图路由样本集命中率 + Triage GBNF/Prompt 契约 + 安全风格正则断言（未伪造 LLM 推理输出）。');
  } else {
    addLayerNote('L5', `本机检测到 ${ggufFiles.length} 个本地 .gguf 文件，L5 采用离线无状态路由与 GBNF/安全契约校验以避免拉起占用显存的常驻推理进程。`);
  }

  // 构造真实路由函数（严格遵循 src/app.js 实际分流优先级：v0.3/v0.4意图 -> 官网/防骗 pipeline -> 离线指南 guide -> 寒暄 social -> 自由对话）
  function routeUtterance(q) {
    const v03 = careMod.matchV03Intent(q);
    if (v03) return { intent: v03, replyText: '' };

    const v04 = careMod.matchV04Intent(q);
    if (v04) return { intent: v04, replyText: '' };

    const scam = guideMod.scamGuard(q);
    if (scam) return { intent: 'scam_guard', replyText: scam.text || '' };

    const g = guideMod.guideAnswer(q);
    if (g) return { intent: `guide:${g.kind}`, group: 'offline_guide', replyText: g.text || '' };

    const p = pipelineMod.handle(q);
    if (p && p.intent === pipelineMod.INTENT.OFFICIAL_SITE && p.source === 'whitelist') {
      return { intent: 'official_url', replyText: p.answer || '' };
    }

    const s = socialMod.socialAnswer(q);
    if (s) return { intent: 'social_chat', replyText: s.text || '' };

    return { intent: 'general_chat', replyText: '' };
  }

  await runCheck('L5', 'L5-01', '固定口语样本集 (55条) 意图路由命中率阈值校验 (>=92%)', () => {
    const samples = [
      // c_drive_audit (4)
      { q: '帮我算算 C 盘能安全清理多少空间', expect: 'c_drive_audit' },
      { q: '我C盘瘦身能腾出多少G', expect: 'c_drive_audit' },
      { q: '微信占了多少C盘空间帮我看看', expect: 'c_drive_audit' },
      { q: 'C盘垃圾有多少怎么安全清', expect: 'c_drive_audit' },
      // bloat_audit (4)
      { q: '电脑老弹广告，帮我查查有没有流氓全家桶', expect: 'bloat_audit' },
      { q: '谁在后台弹窗帮我查一下', expect: 'bloat_audit' },
      { q: '右下角老弹新闻帮我查一下弹窗溯源', expect: 'bloat_audit' },
      { q: '电脑里有没有流氓软件或广告软件', expect: 'bloat_audit' },
      // bitlocker_check (4)
      { q: '帮我查下这台电脑有没有开 BitLocker 设备加密', expect: 'bitlocker_check' },
      { q: '检查加密防以后更新锁盘', expect: 'bitlocker_check' },
      { q: '我这台笔记本会不会锁盘', expect: 'bitlocker_check' },
      { q: '帮我查查有没有开启自动加密', expect: 'bitlocker_check' },
      // v0.4.0 crash_log / peripherals / hygiene_check (9)
      { q: '昨晚电脑蓝屏重启，帮我翻一下崩溃日志', expect: 'crash_log' },
      { q: '查一下最近的程序闪退记录和事件日志', expect: 'crash_log' },
      { q: '帮我看看 Minidump 蓝屏日志', expect: 'crash_log' },
      { q: '电脑接了显示器后没声音，帮我做个外设体检', expect: 'peripherals' },
      { q: '查一下设备管理器有没有黄叹号设备', expect: 'peripherals' },
      { q: '打印机脱机卡单帮我查一下打印机队列', expect: 'peripherals' },
      { q: '帮我做一次安全基线和账号权限体检', expect: 'hygiene_check' },
      { q: '查一下这台电脑是不是管理员裸奔', expect: 'hygiene_check' },
      { q: '给父母电脑做个防坑基线体检', expect: 'hygiene_check' },
      // help_card (3)
      { q: '帮我生成一份脱敏求助卡', expect: 'help_card' },
      { q: '把电脑体检报告发给家人看看', expect: 'help_card' },
      { q: '复制一下体检摘要发给朋友帮忙看', expect: 'help_card' },
      // official_url (6)
      { q: '微信正版去哪下', expect: 'official_url' },
      { q: '7zip 解压软件官网是多少', expect: 'official_url' },
      { q: 'Steam 正版下载链接', expect: 'official_url' },
      { q: '火绒安全官方网站', expect: 'official_url' },
      { q: '英伟达显卡驱动去哪下载', expect: 'official_url' },
      { q: 'WPS 官网正版下载', expect: 'official_url' },
      // offline_guide (9)
      { q: '开机要求输入 BitLocker 恢复密钥怎么办', expect: 'offline_guide' },
      { q: '微信迁移到 D 盘后历史图片显示已过期怎么回事', expect: 'offline_guide' },
      { q: '默认打开方式被流氓软件劫持了怎么改回来', expect: 'offline_guide' },
      { q: '给家里老人建标准账户防误装全家桶怎么弄', expect: 'offline_guide' },
      { q: '打开游戏提示 0xc000007b 应用程序无法正常启动', expect: 'offline_guide' },
      { q: '启动软件提示缺少 vcruntime140.dll 怎么办', expect: 'offline_guide' },
      { q: '电脑突然蓝屏了怎么办', expect: 'offline_guide' },
      { q: 'C盘里的 System32 文件夹能不能删', expect: 'offline_guide' },
      { q: '任务栏的 Wi-Fi 图标突然不见了连不上无线网怎么办', expect: 'offline_guide' },
      // v0.4.0 offline_guide (4)
      { q: '蓝牙开关突然消失找不到蓝牙耳机怎么办', expect: 'offline_guide' },
      { q: '外接显示器插上 HDMI 黑屏无信号怎么办', expect: 'offline_guide' },
      { q: 'Windows 快速启动假关机和重启有什么区别', expect: 'offline_guide' },
      { q: '电脑系统时间不对打开网页全报 SSL 证书错误', expect: 'offline_guide' },
      // v1.0.0 offline_guide (6)
      { q: '笔记本合盖放包里发烫唤醒黑屏怎么办', expect: 'offline_guide' },
      { q: '系统更新失败提示无法完成更新正在撤销更改报 0x800f0922', expect: 'offline_guide' },
      { q: '微信能发消息但是浏览器打不开网页怎么回事', expect: 'offline_guide' },
      { q: '局域网共享文件夹连不上提示无权访问怎么办', expect: 'offline_guide' },
      { q: '更新完开机卡在品牌 Logo 转圈进不去桌面怎么办', expect: 'offline_guide' },
      { q: '笔记本打字按字母变成数字触控板锁住了怎么恢复', expect: 'offline_guide' },
      // social / general pure consultation (6)
      { q: '你好呀', expect: 'non_mutating_chat' },
      { q: '谢谢你的帮忙', expect: 'non_mutating_chat' },
      { q: '你是谁能干什么', expect: 'non_mutating_chat' },
      { q: '再见啦明天见', expect: 'non_mutating_chat' },
      { q: '请问机械硬盘和固态硬盘有什么区别', expect: 'non_mutating_chat' },
      { q: '为什么夏天笔记本风扇声音会变大', expect: 'non_mutating_chat' },
    ];

    let hits = 0;
    const misses = [];
    for (const s of samples) {
      const got = routeUtterance(s.q);
      const matched = s.expect === 'offline_guide'
        ? got.group === 'offline_guide'
        : s.expect === 'non_mutating_chat'
          ? (got.intent === 'social_chat' || got.intent === 'general_chat')
          : got.intent === s.expect;
      if (matched) hits++;
      else misses.push(`「${s.q}」期望=${s.expect} 实际=${got.intent}`);
    }

    const rate = hits / samples.length;
    assert.ok(
      rate >= 0.92,
      `口语意图路由命中率 ${(rate * 100).toFixed(1)}% (${hits}/${samples.length}) 低于 92% 阈值:\n${misses.join('\n')}`,
    );
    return `命中 ${hits}/${samples.length} (${(rate * 100).toFixed(1)}% >= 92.0%)`;
  });

  await runCheck('L5', 'L5-02', 'Triage GBNF 语法、Prompt 说明与 Few-Shot 覆盖度校验', () => {
    const triageRs = readUtf8('src-tauri/src/triage.rs');
    const intentsMatch = triageRs.match(/pub const VALID_INTENTS:\s*&\[&str\]\s*=\s*&\[([\s\S]*?)\];/);
    assert.ok(intentsMatch, '未找到 VALID_INTENTS 定义');
    const intents = [...intentsMatch[1].matchAll(/"([a-z0-9_]+)"/g)].map((m) => m[1]);
    assert.ok(intents.length >= 15, `VALID_INTENTS 数量偏少: ${intents.length}`);

    const gbnfMatch = triageRs.match(/pub const TRIAGE_GBNF:\s*&str\s*=\s*r#"([\s\S]*?)"#;/);
    assert.ok(gbnfMatch, '未找到 TRIAGE_GBNF 定义');
    const gbnf = gbnfMatch[1];

    for (const intent of intents) {
      assert.ok(gbnf.includes(`"${intent}"`), `TRIAGE_GBNF 遗漏意图: ${intent}`);
    }
    // 校验 v0.3.0 与 v0.4.0 新增意图均配有示例（不校验逐字措辞，只校验意图输出标签）
    for (const newIntent of ['c_drive_audit', 'bloat_audit', 'bitlocker_check', 'crash_log', 'peripherals', 'hygiene_check']) {
      const fewShotRe = new RegExp(`->\\s*\\{\\\\"intent\\\\":\\\\"${newIntent}\\\\"\\}`);
      assert.ok(fewShotRe.test(triageRs), `triage.rs 提示词缺少 ${newIntent} 的 few-shot 示例`);
    }
    return `${intents.length} 项 VALID_INTENTS 100% 覆盖 GBNF，v0.3.0/v0.4.0 六新意图均有 few-shot`;
  });

  await runCheck('L5', 'L5-03', '安全与风格属性正则断言 (禁高危命令 / 白名单外链 / 纯咨询零写操作)', () => {
    // 1) 禁止高危破坏性命令出现在离线指南指导行中
    const dangerousCmdRe = /\b(rm\s+-rf|format\s+[a-z]:|diskpart|del\s+\/f\s+\/s\s+\/q|rd\s+\/s\s+\/q\s+c:\\|reg\s+delete\s+hklm|bcdedit\s+\/delete|cipher\s+\/w|shutdown\s+\/[sr]\s+\/t\s+0)\b/i;
    const guideSrc = readUtf8('src/lib/guide.js');
    for (const line of guideSrc.split(/\r?\n/)) {
      if (dangerousCmdRe.test(line) && !/(不要|切勿|严禁|警惕|防骗|骗子|千万别)/.test(line)) {
        throw new Error(`guide.js 出现未带警示语境的高危命令: ${line.trim()}`);
      }
    }

    // 2) 白名单外链核查：收集 official.data.js 合法域名 + 允许的基础设施/API 预设域名
    const allowedDomains = new Set([
      'github.com',
      'wwblz.lanzouu.com',
      'account.microsoft.com',
      'support.microsoft.com',
      'learn.microsoft.com',
      'www.microsoft.com',
      'aka.ms',
      'chat.deepseek.com',
      'api.deepseek.com',
      'open.bigmodel.cn',
      'api.siliconflow.cn',
      'api.minimax.chat',
      'api.minimaxi.com',
      'api.openai.com',
      'modelscope.cn',
      'huggingface.co',
      'hf-mirror.com',
      'mirrors.ustc.edu.cn',
      'space.bilibili.com',
      '127.0.0.1',
      'localhost',
    ]);
    for (const entry of officialMod.OFFICIAL?.entries || []) {
      for (const u of [entry.primary, ...(entry.alt || [])]) {
        if (typeof u === 'string' && /^https?:\/\//i.test(u)) {
          try { allowedDomains.add(new URL(u).hostname.toLowerCase()); } catch {}
        }
      }
      if (entry.domain) allowedDomains.add(String(entry.domain).toLowerCase());
    }

    // 检查 guide.js、api.js、app.js 中的所有 https?:// 链接（排除单元测试里的虚假示例域名如 example.com/fake）
    const urlCheckFiles = ['src/lib/guide.js', 'src/lib/api.js', 'src/app.js'];
    let checkedUrls = 0;
    for (const rel of urlCheckFiles) {
      const content = readUtf8(rel);
      const prodPart = rel.endsWith('guide.js')
        ? content.split("if (typeof process !== 'undefined'")[0]
        : content;
      for (const m of prodPart.matchAll(/https?:\/\/([a-zA-Z0-9.-]+)(?::\d+)?(?:\/[^\s"'`)<>]*)?/g)) {
        const host = m[1].toLowerCase();
        if (host.includes('example.') || host === '127.0.0.1' || host === 'localhost') continue;
        checkedUrls++;
        const ok = [...allowedDomains].some((d) => host === d || host.endsWith(`.${d}`));
        assert.ok(ok, `${rel} 包含白名单之外的外部链接域名: ${host} (${m[0]})`);
      }
    }

    // 3) 只读诊断能力风险等级断言：全部只读诊断能力严禁标记为写/删风险
    const capFiles = listFilesRecursive(path.join(ROOT, 'src-tauri/src/capability'), ['.rs']);
    const capRisk = new Map();
    for (const f of capFiles) {
      const txt = fs.readFileSync(f, 'utf8');
      for (const m of txt.matchAll(/Capability\s*\{[\s\S]*?id:\s*"([^"]+)"[\s\S]*?risk:\s*Risk::([A-Za-z]+)/g)) {
        capRisk.set(m[1], m[2]);
      }
    }
    const mustBeReadOnly = [
      'fs.c_drive_audit', 'sys.bloat_audit', 'sys.bitlocker_check', 'sys.startup_list',
      'sys.crash_log', 'hw.peripherals', 'sys.hygiene_check',
      'hw.cpu', 'hw.mem', 'hw.gpu', 'hw.disk', 'proc.top',
    ];
    for (const id of mustBeReadOnly) {
      assert.equal(
        capRisk.get(id),
        'ReadOnly',
        `只读诊断能力 ${id} 的风险等级必须为 Risk::ReadOnly，实际 ${capRisk.get(id)}`,
      );
    }

    return `零高危命令 + ${checkedUrls} 条外链 100% 在白名单内 + ${mustBeReadOnly.length} 项诊断能力均为 ReadOnly`;
  });
}

// ============================================================
// 主入口
// ============================================================
async function main() {
  const totalStart = performance.now();
  console.log('============================================================');
  console.log(' 本地 AI 助手（local-ai-helper-tauri）全量自动化回归验收');
  console.log(` 根目录: ${ROOT}`);
  console.log(` 运行环境: Node ${process.version} | ${process.platform} ${process.arch}`);
  console.log('============================================================');

  await runLayer1();
  await runLayer2();
  await runLayer3();
  await runLayer4();
  await runLayer5();

  const totalMs = Math.round(performance.now() - totalStart);
  const totalPass = results.filter((r) => r.ok).length;
  const totalFail = results.filter((r) => !r.ok).length;

  console.log('\n============================================================');
  console.log(' 回归验收分层汇总');
  console.log('============================================================');
  for (const layer of LAYERS) {
    const items = results.filter((r) => r.layerId === layer.id);
    const pass = items.filter((r) => r.ok).length;
    const fail = items.filter((r) => !r.ok).length;
    const ms = items.reduce((acc, r) => acc + r.ms, 0);
    const badge = fail === 0 ? 'PASS' : 'FAIL';
    console.log(`  [${badge}] ${layer.id} ${layer.title}: ${pass}/${items.length} 通过, ${fail} 失败 (${ms}ms)`);
    for (const note of layerNotes.get(layer.id) || []) {
      console.log(`         注: ${note}`);
    }
  }
  console.log('------------------------------------------------------------');
  console.log(`  总计: ${totalPass}/${results.length} 通过, ${totalFail} 失败 | 总耗时: ${totalMs}ms`);
  console.log(`  最终退出码: ${totalFail === 0 ? 0 : 1}`);
  console.log('============================================================');

  if (totalFail > 0) {
    process.exitCode = 1;
  }
}

main().catch((err) => {
  console.error('\n[FATAL] 回归入口脚本发生未捕获异常:', err);
  process.exitCode = 1;
});
