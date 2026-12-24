#!/usr/bin/env node
// ============================================================
// scripts/package-release.mjs —— 统一发版产物打包与 SHA256SUMS.txt 生成器
//
// 作用：
//   1. 从 src-tauri/Cargo.toml 严格读取当前版本号（严禁硬编码）；
//   2. 按「当前版本号匹配 + 最新修改时间优先」精准筛选 NSIS 安装包，
//      杜绝误拷 target/release/bundle/nsis 下历史遗留的旧版本安装包；
//   3. 同步打好免安装便携版 LocalAIHelper_<ver>_windows_x64_portable.zip
//      （含 local-ai-helper.exe、hardware.ps1 与 assets/runtime/）；
//   4. 统一流式计算安装版与便携版的真实 SHA-256 并生成 UTF-8 无 BOM 的 SHA256SUMS.txt。
//
// 用法：
//   node scripts/package-release.mjs [--out "D:\antigravity\v1.0.0-release-kit"] [--build]
// ============================================================

import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');

function argOf(flag, fallback) {
  const idx = process.argv.indexOf(flag);
  if (idx >= 0 && process.argv[idx + 1]) return process.argv[idx + 1];
  return fallback;
}

const cargoToml = fs.readFileSync(path.join(ROOT, 'src-tauri', 'Cargo.toml'), 'utf8');
const version = cargoToml.match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) {
  console.error('未能从 src-tauri/Cargo.toml 读取 version');
  process.exit(1);
}

const outDir = path.resolve(argOf('--out', path.join(ROOT, 'dist-release', `v${version}`)));
const runBuild = process.argv.includes('--build');

if (runBuild) {
  console.log(`[1/4] 执行 cargo tauri build --bundles nsis (v${version})...`);
  const env = { ...process.env };
  const cargoBin = path.join(os.homedir(), '.cargo', 'bin');
  if (fs.existsSync(cargoBin) && !(env.PATH || '').toLowerCase().includes(cargoBin.toLowerCase())) {
    env.PATH = `${cargoBin};${env.PATH || ''}`;
  }
  const b = spawnSync('cargo', ['tauri', 'build', '--bundles', 'nsis'], {
    cwd: ROOT,
    env,
    stdio: 'inherit',
  });
  if (b.status !== 0) {
    console.error(`构建失败，退出码 ${b.status}`);
    process.exit(b.status || 1);
  }
}

fs.mkdirSync(outDir, { recursive: true });

// 1. 按当前版本号 + 最新修改时间精准定位 NSIS 安装包（绝不误拷历史旧包）
const nsisDir = path.join(ROOT, 'src-tauri', 'target', 'release', 'bundle', 'nsis');
if (!fs.existsSync(nsisDir)) {
  console.error(`未找到 NSIS 输出目录：${nsisDir}（请先运行 cargo tauri build --bundles nsis 或传 --build）`);
  process.exit(1);
}

const nsisCandidates = fs
  .readdirSync(nsisDir)
  .filter((name) => name.toLowerCase().endsWith('.exe') && name.includes(version))
  .map((name) => {
    const full = path.join(nsisDir, name);
    return { name, full, mtimeMs: fs.statSync(full).mtimeMs };
  })
  .sort((a, b) => b.mtimeMs - a.mtimeMs);

if (!nsisCandidates.length) {
  console.error(`在 ${nsisDir} 未找到包含版本号 ${version} 的 .exe 安装包，拒绝使用旧版本产物！`);
  process.exit(1);
}

const setupSrc = nsisCandidates[0].full;
const setupFilename = `LocalAIHelper_${version}_x64-setup.exe`;
const setupDest = path.join(outDir, setupFilename);
fs.copyFileSync(setupSrc, setupDest);
console.log(`[2/4] 已筛选并输出安装版：${setupFilename} (源: ${path.basename(setupSrc)})`);

// 2. 组装并压缩便携版 ZIP（LocalAIHelper_<version>_windows_x64_portable.zip）
const exeSrc = path.join(ROOT, 'src-tauri', 'target', 'release', 'local-ai-helper.exe');
if (!fs.existsSync(exeSrc)) {
  console.error(`未找到 Release 主程序：${exeSrc}`);
  process.exit(1);
}

const portableFilename = `LocalAIHelper_${version}_windows_x64_portable.zip`;
const portableDest = path.join(outDir, portableFilename);
const staging = fs.mkdtempSync(path.join(os.tmpdir(), 'lah-portable-stage-'));
try {
  fs.copyFileSync(exeSrc, path.join(staging, 'local-ai-helper.exe'));
  const hwPs1 = path.join(ROOT, 'assets', 'hardware.ps1');
  if (fs.existsSync(hwPs1)) {
    fs.copyFileSync(hwPs1, path.join(staging, 'hardware.ps1'));
  }
  const rtSrc = path.join(ROOT, 'assets', 'runtime');
  if (fs.existsSync(rtSrc)) {
    fs.cpSync(rtSrc, path.join(staging, 'runtime'), { recursive: true });
  }
  if (fs.existsSync(portableDest)) fs.rmSync(portableDest, { force: true });

  const psCmd = `Compress-Archive -Path '${staging.replace(/'/g, "''")}\\*' -DestinationPath '${portableDest.replace(/'/g, "''")}' -CompressionLevel Optimal -Force`;
  const zipRes = spawnSync(
    'powershell.exe',
    ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', psCmd],
    { windowsHide: true, encoding: 'utf8' },
  );
  if (zipRes.status !== 0) {
    console.error(`生成便携版 ZIP 失败：${zipRes.stderr || zipRes.stdout}`);
    process.exit(1);
  }
  console.log(`[3/4] 已生成便携版：${portableFilename}`);
} finally {
  fs.rmSync(staging, { recursive: true, force: true });
}

// 3. 流式计算真实 SHA-256 并生成 UTF-8 无 BOM 的 SHA256SUMS.txt
function sha256File(p) {
  const hash = crypto.createHash('sha256');
  const fd = fs.openSync(p, 'r');
  const buf = Buffer.allocUnsafe(65536);
  try {
    let n = 0;
    while ((n = fs.readSync(fd, buf, 0, buf.length, null)) > 0) {
      hash.update(buf.subarray(0, n));
    }
  } finally {
    fs.closeSync(fd);
  }
  return hash.digest('hex');
}

const setupSha = sha256File(setupDest);
const portableSha = sha256File(portableDest);
const sumsContent = `${setupSha}  ${setupFilename}\n${portableSha}  ${portableFilename}\n`;
const sumsPath = path.join(outDir, 'SHA256SUMS.txt');
fs.writeFileSync(sumsPath, sumsContent, 'utf8');

console.log(`[4/4] 已生成 SHA256SUMS.txt：`);
console.log(sumsContent.trim());
console.log(
  JSON.stringify({
    ok: true,
    version,
    outDir,
    setup: { filename: setupFilename, bytes: fs.statSync(setupDest).size, sha256: setupSha },
    portable: { filename: portableFilename, bytes: fs.statSync(portableDest).size, sha256: portableSha },
    sumsPath,
  }),
);
