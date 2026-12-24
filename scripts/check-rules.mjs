#!/usr/bin/env node
// ============================================================
// scripts/check-rules.mjs —— 内置规则与抗腐烂资产自检工具（v1.0.0）
//
// 用法：
//   node scripts/check-rules.mjs          # 离线静态全量校验（纳入 verify-all.mjs）
//   node scripts/check-rules.mjs --live   # 额外联网批量探测官网 HTTPS 存活状态
// ============================================================

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { OFFICIAL } from '../src/lib/official.data.js';
import { lintTone } from '../src/lib/typo.js';
import { validatePatchPayload, containsForbiddenGuideCmd, isSafePatchUrl } from '../src/lib/patch.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');

const isLive = process.argv.includes('--live');
const failures = [];
const stats = {
  officialCount: 0,
  yamlCount: 0,
  recipeCount: 0,
  guideCount: 0,
  patchExampleValid: false,
  liveChecked: 0,
  liveOk: 0,
};

function fail(msg) {
  failures.push(msg);
  console.error(`[FAIL] ${msg}`);
}

function pass(msg) {
  console.log(`[PASS] ${msg}`);
}

// 1. 核验 official.data.js & official.yaml 一致性、HTTPS、防黑名单
function checkOfficialWhitelist() {
  const entries = OFFICIAL?.entries || [];
  stats.officialCount = entries.length;
  if (entries.length < 60) {
    fail(`official.data.js 条目数异常偏少：${entries.length}`);
    return;
  }
  const seenIds = new Set();
  for (const e of entries) {
    if (!e.id || seenIds.has(e.id)) {
      fail(`官网条目 id 缺失或重复：${e.id}`);
    }
    seenIds.add(e.id);
    const urls = [e.primary, e.download, ...(e.alt || [])].filter(Boolean);
    for (const u of urls) {
      if (!String(u).startsWith('https://')) {
        fail(`官网 ${e.id} 含非 https 链接：${u}`);
      }
      if (!isSafePatchUrl(u)) {
        fail(`官网 ${e.id} 的链接未通过安全域名/HTTPS 校验：${u}`);
      }
    }
    if (e.note && !lintTone(e.note).ok) {
      fail(`官网 ${e.id} note 未通过语气零说教检查`);
    }
  }

  const yamlRaw = fs.readFileSync(path.join(ROOT, 'assets', 'official.yaml'), 'utf8');
  const yamlIds = [...yamlRaw.matchAll(/^\s*-\s*id:\s*([a-z0-9_-]+)/gim)].map((m) => m[1]);
  stats.yamlCount = yamlIds.length;
  if (yamlIds.length !== entries.length) {
    fail(`assets/official.yaml (${yamlIds.length}) 与 official.data.js (${entries.length}) 条目数不一致`);
  } else {
    pass(`官网白名单一致性通过（${entries.length} 条，全 HTTPS，零黑名单冲突）`);
  }
}

// 2. 核验 recipe.rs 三层抗腐烂字段完整性
function checkRecipes() {
  const rs = fs.readFileSync(path.join(ROOT, 'src-tauri', 'src', 'capability', 'recipe.rs'), 'utf8');
  const recipeMatches = [...rs.matchAll(/Recipe\s*\{[\s\S]*?note:\s*"[^"]+",\s*\}/g)];
  stats.recipeCount = recipeMatches.length;
  if (recipeMatches.length < 5) {
    fail(`recipe.rs 安装配方数量异常：${recipeMatches.length}`);
    return;
  }
  for (const m of recipeMatches) {
    const block = m[0];
    const id = (block.match(/id:\s*"([^"]+)"/) || [])[1] || 'unknown';
    const url = (block.match(/url:\s*"([^"]+)"/) || [])[1] || '';
    const wg = (block.match(/winget_id:\s*"([^"]+)"/) || [])[1] || '';
    const official = (block.match(/official_url:\s*"([^"]+)"/) || [])[1] || '';
    const signers = block.match(/expected_signers:\s*&\[([^\]]+)\]/);
    if (!url.startsWith('https://')) fail(`配方 ${id} 缺少 https url`);
    if (!wg || !wg.includes('.')) fail(`配方 ${id} 缺少合法 winget_id`);
    if (!official.startsWith('https://')) fail(`配方 ${id} 缺少 https official_url`);
    if (!signers) fail(`配方 ${id} 缺少 expected_signers 发行商白名单`);
  }
  pass(`三层抗腐烂安装配方校验通过（${recipeMatches.length} 款，含 WinGet ID / 签名发行商 / 根官网）`);
}

// 3. 核验 guide.js 离线剧本零危险命令与语法规范
function checkGuideRules() {
  const src = fs.readFileSync(path.join(ROOT, 'src', 'lib', 'guide.js'), 'utf8');
  const kinds = [...src.matchAll(/kind:\s*'([a-z0-9_]+)'/g)].map((m) => m[1]);
  const uniq = new Set(kinds);
  stats.guideCount = uniq.size;
  if (uniq.size < 40) {
    fail(`guide.js 离线剧本条目数偏少：${uniq.size}`);
  }
  if (containsForbiddenGuideCmd(src.replace(/不教[^\n]+/g, ''))) {
    // guide.js 中仅允许作为反面禁止示例（如「切勿」「别用」「不要」），确保未出现裸危险指令
    const lines = src.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (containsForbiddenGuideCmd(line) && !/(切勿|不要|严禁|别用|不教|禁止|误)/.test(line)) {
        fail(`guide.js 第 ${i + 1} 行疑似含未加警示前缀的危险命令：${line.trim()}`);
      }
    }
  }
  pass(`离线排查剧本静态审计通过（${uniq.size} 类唯一剧本，零高危命令泄漏）`);
}

// 4. 核验 docs/patch-example.json 符合补丁 Schema 与安全规范
function checkPatchExample() {
  const samplePath = path.join(ROOT, 'docs', 'patch-example.json');
  if (!fs.existsSync(samplePath)) {
    fail('缺少 docs/patch-example.json 样例文件');
    return;
  }
  try {
    const raw = JSON.parse(fs.readFileSync(samplePath, 'utf8'));
    const res = validatePatchPayload(raw);
    if (!res.ok || res.rejected.length > 0 || !res.official.length || !res.guides.length) {
      fail(`docs/patch-example.json 校验失败：${res.rejected.join('; ')}`);
    } else {
      stats.patchExampleValid = true;
      pass(`补丁模板 docs/patch-example.json 校验通过（官网 ${res.official.length} 条 + 剧本 ${res.guides.length} 条）`);
    }
  } catch (e) {
    fail(`docs/patch-example.json JSON 解析失败：${e.message}`);
  }
}

// 5. 可选 --live 联网批量核验官网根域存活状态
async function checkLiveUrls() {
  if (!isLive) return;
  console.log('\n── 联网存活探测（--live） ──');
  const entries = OFFICIAL?.entries || [];
  const concurrency = 8;
  let cursor = 0;
  const dead = [];

  async function worker() {
    while (cursor < entries.length) {
      const e = entries[cursor++];
      stats.liveChecked++;
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 6000);
      try {
        const res = await fetch(e.primary, {
          method: 'HEAD',
          redirect: 'follow',
          signal: controller.signal,
          headers: { 'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)' },
        });
        if (res.status < 500) {
          stats.liveOk++;
        } else {
          dead.push(`${e.id} (${e.primary}) -> HTTP ${res.status}`);
        }
      } catch (err) {
        dead.push(`${e.id} (${e.primary}) -> ${err.name || err.message}`);
      } finally {
        clearTimeout(timer);
      }
    }
  }

  await Promise.all(Array.from({ length: concurrency }, () => worker()));
  console.log(`[LIVE] 存活 ${stats.liveOk}/${stats.liveChecked}`);
  if (dead.length) {
    console.log('[LIVE WARN] 超时或返回 5xx 的站点（可能是国内网络波动）：');
    for (const d of dead) console.log(`  - ${d}`);
  }
}

async function main() {
  checkOfficialWhitelist();
  checkRecipes();
  checkGuideRules();
  checkPatchExample();
  await checkLiveUrls();

  console.log('\n── 规则自检汇总 ──');
  console.log(JSON.stringify({ ok: failures.length === 0, stats, failuresCount: failures.length }));
  if (failures.length > 0) {
    process.exitCode = 1;
  }
}

main();
