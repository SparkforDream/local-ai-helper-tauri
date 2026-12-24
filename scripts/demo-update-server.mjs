#!/usr/bin/env node
// ============================================================
// scripts/demo-update-server.mjs —— 本地在线更新演示源（零依赖）
//
// 用法：
//   node scripts/demo-update-server.mjs
//   node scripts/demo-update-server.mjs --port 18999 --version 1.0.1 --file "D:\antigravity\v1.0.0-release-kit\LocalAIHelper_1.0.0_x64-setup.exe"
//
// 启动后在桌面端「设置 → 版本与更新」填入：
//   http://127.0.0.1:18999/latest
// 点「保存更新源 → 检查更新 → 软件内下载并校验 → 立即安装并重启」，即可本机零外网完整跑通！
// ============================================================

import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

function argOf(name, fallback) {
  const idx = process.argv.indexOf(name);
  if (idx >= 0 && process.argv[idx + 1]) return process.argv[idx + 1];
  return fallback;
}

const port = Number(argOf('--port', '18999'));
const version = argOf('--version', '1.0.1');
const defaultExe = 'D:\\antigravity\\v1.0.0-release-kit\\LocalAIHelper_1.0.0_x64-setup.exe';
const fallbackExe = path.resolve(
  process.cwd(),
  'src-tauri',
  'target',
  'release',
  'bundle',
  'nsis',
  '本地AI助手_1.0.0_x64-setup.exe',
);
const filePath = argOf('--file', fs.existsSync(defaultExe) ? defaultExe : fallbackExe);

if (!fs.existsSync(filePath)) {
  console.error(`找不到安装包文件：${filePath}`);
  console.error('请通过 --file 指定已有 setup.exe 路径。');
  process.exit(1);
}

const stat = fs.statSync(filePath);
const sha256 = crypto.createHash('sha256').update(fs.readFileSync(filePath)).digest('hex');
const servedName = `LocalAIHelper_${version}_x64-setup.exe`;
const sumsBody = `${sha256}  ${servedName}\n`;

const server = http.createServer((req, res) => {
  const urlPath = decodeURIComponent(new URL(req.url || '/', 'http://127.0.0.1').pathname);
  if (urlPath === '/latest/SHA256SUMS.txt') {
    res.writeHead(200, {
      'Content-Type': 'text/plain; charset=utf-8',
      'Content-Length': Buffer.byteLength(sumsBody),
    });
    if (req.method !== 'HEAD') res.end(sumsBody);
    else res.end();
    console.log(`[${req.method}] ${urlPath} -> 200 (${servedName})`);
    return;
  }
  if (urlPath === `/latest/${servedName}`) {
    res.writeHead(200, {
      'Content-Type': 'application/octet-stream',
      'Content-Length': stat.size,
    });
    if (req.method === 'HEAD') {
      res.end();
    } else {
      fs.createReadStream(filePath).pipe(res);
    }
    console.log(`[${req.method}] ${urlPath} -> 200 (${stat.size} bytes)`);
    return;
  }
  res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
  res.end('Not Found');
});

server.listen(port, '127.0.0.1', () => {
  console.log('============================================================');
  console.log(' 本地 AI 助手 · 本机在线更新演示源已启动');
  console.log(` 更新源地址 : http://127.0.0.1:${port}/latest`);
  console.log(` 校验清单   : http://127.0.0.1:${port}/latest/SHA256SUMS.txt`);
  console.log(` 模拟新版本 : v${version} (${servedName})`);
  console.log(` 安装包体积 : ${stat.size} bytes`);
  console.log(` SHA-256    : ${sha256}`);
  console.log('============================================================');
  console.log('在软件「设置 → 版本与更新」粘贴上方更新源地址，点「保存更新源 → 检查更新」即可本地跑通！');
});
