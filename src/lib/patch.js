// ============================================================
// patch.js —— 本地外部 JSON 规则补丁纯逻辑校验与合并层（零 DOM 依赖）
//
// 供 pipeline.js / guide.js / app.js / scripts/check-rules.mjs /
// scripts/verify-all.mjs 直接导入，无任何副本或 Mock。
// ============================================================

import { judgeDomain } from './trust.js';

const BLOCKED_DOMAINS = [
  'onlinedown.net', 'pc6.com', 'crsky.com', 'downza.cn', 'skycn.com',
  'mydown.com', 'softonic.com', 'zol.com.cn', 'pconline.com.cn',
  'xitongzhijia.net', 'xitongtiandi.net', '51xiazai.cn', 'downcc.com',
  'cr173.com', 'uzzf.com', 'ddooo.com', 'xpgod.com', '9ht.com',
  'kkx.net', 'pcsoft.com.cn', '2345.com', '360doc.com',
];

const ABUSED_TLDS = new Set([
  'top', 'xyz', 'buzz', 'click', 'download', 'site', 'online', 'store',
  'shop', 'vip', 'work', 'live', 'fun', 'icu', 'cyou', 'rest', 'biz',
  'info', 'link', 'host', 'press', 'space', 'website', 'tech', 'life',
  'world', 'today', 'sale', 'deal', 'bid',
]);

const SUSPECT_HOST_SUBSTR = [
  'xiazai', 'guanwang', 'zhengban', 'zhongwen', 'mianfei',
  'pojie', 'crack', 'keygen', 'pcsoft',
];

const FORBIDDEN_GUIDE_CMDS = [
  'rd /s',
  'rmdir /s',
  'del /f /s',
  'del /s /q',
  'format ',
  'diskpart',
  'bcdedit',
  'reg delete',
  'remove-item -recurse -force',
  'stop-service windefend',
  'set-mppreference -disablerealtimemonitoring',
];

const SAFE_ID_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/i;

function extractHost(url) {
  try {
    const u = new URL(String(url || '').trim());
    if (u.protocol !== 'https:') return '';
    return u.hostname.toLowerCase();
  } catch {
    return '';
  }
}

const KNOWN_SAFE_ROOTS = ['163.com', 'qq.com', '126.com', 'crystalmark.info'];

export function isSafePatchUrl(url) {
  const host = extractHost(url);
  if (!host || !host.includes('.')) return false;
  if (BLOCKED_DOMAINS.some((d) => host === d || host.endsWith(`.${d}`))) return false;
  if (KNOWN_SAFE_ROOTS.some((d) => host === d || host.endsWith(`.${d}`))) return true;
  const parts = host.split('.');
  const tld = parts[parts.length - 1] || '';
  const sld = parts.length >= 2 ? parts[parts.length - 2] : host;
  if (ABUSED_TLDS.has(tld)) return false;
  if (SUSPECT_HOST_SUBSTR.some((s) => sld.includes(s))) return false;
  const judged = judgeDomain(host, [], null);
  return judged.score >= 45;
}

export function containsForbiddenGuideCmd(text) {
  const low = String(text || '').toLowerCase();
  return FORBIDDEN_GUIDE_CMDS.some((c) => low.includes(c));
}

export function validateOfficialPatchEntry(raw) {
  if (!raw || typeof raw !== 'object') {
    return { ok: false, reason: '官网补丁条目不是对象' };
  }
  const id = String(raw.id || '').trim().toLowerCase();
  const name = String(raw.name || '').trim();
  const primary = String(raw.primary || '').trim();
  if (!SAFE_ID_RE.test(id)) {
    return { ok: false, reason: 'id 仅允许字母数字和连字符/下划线' };
  }
  if (!name || name.length > 64) {
    return { ok: false, reason: 'name 不能为空或超过 64 字' };
  }
  if (!isSafePatchUrl(primary)) {
    return { ok: false, reason: 'primary 必须是安全 https:// 域名（高危站已拦截）' };
  }
  const download = String(raw.download || primary).trim();
  if (!isSafePatchUrl(download)) {
    return { ok: false, reason: 'download 必须是安全 https:// 域名' };
  }
  const altRaw = Array.isArray(raw.alt) ? raw.alt : [];
  const alt = [];
  for (const a of altRaw) {
    const s = String(a || '').trim();
    if (!s) continue;
    if (!isSafePatchUrl(s)) {
      return { ok: false, reason: `alt 含不安全链接：${s}` };
    }
    alt.push(s);
  }
  const domain = String(raw.domain || extractHost(primary)).trim().toLowerCase();
  if (!isSafePatchUrl(`https://${domain}/`)) {
    return { ok: false, reason: `domain 不安全：${domain}` };
  }
  const aliases = (Array.isArray(raw.aliases) ? raw.aliases : [])
    .map((s) => String(s || '').trim())
    .filter((s) => s.length >= 2 && s.length <= 40)
    .slice(0, 24);
  if (!aliases.length) aliases.push(name.toLowerCase());

  const trap = (Array.isArray(raw.trap) ? raw.trap : [])
    .map((s) => String(s || '').trim())
    .filter(Boolean)
    .slice(0, 8);

  return {
    ok: true,
    entry: {
      id,
      name,
      aliases,
      primary,
      download,
      domain,
      alt,
      note: String(raw.note || '').trim().slice(0, 240),
      trap,
      typoIsTrap: Boolean(raw.typoIsTrap),
      _patched: true,
    },
  };
}

export function validateGuidePatchRule(raw) {
  if (!raw || typeof raw !== 'object') {
    return { ok: false, reason: '剧本补丁条目不是对象' };
  }
  const kind = String(raw.kind || '').trim().toLowerCase();
  const tag = String(raw.tag || '').trim();
  const text = String(raw.text || '').trim();
  if (!SAFE_ID_RE.test(kind)) {
    return { ok: false, reason: 'kind 仅允许字母数字和连字符/下划线' };
  }
  if (!tag || tag.length > 40) {
    return { ok: false, reason: 'tag 不能为空或超过 40 字' };
  }
  if (!text || text.length > 2000) {
    return { ok: false, reason: 'text 不能为空或超过 2000 字' };
  }
  if (containsForbiddenGuideCmd(text)) {
    return { ok: false, reason: '剧本文本含禁止的高危破坏命令，已拦截' };
  }
  const keywords = (Array.isArray(raw.keywords) ? raw.keywords : [])
    .map((k) => String(k || '').trim().toLowerCase())
    .filter((k) => k.length >= 2 && k.length <= 40)
    .slice(0, 20);
  if (!keywords.length) {
    return { ok: false, reason: 'keywords 至少需要 1 个不少于 2 字的触发关键词' };
  }
  const excludeKeywords = (Array.isArray(raw.excludeKeywords) ? raw.excludeKeywords : [])
    .map((k) => String(k || '').trim().toLowerCase())
    .filter((k) => k.length >= 2 && k.length <= 40)
    .slice(0, 12);

  return {
    ok: true,
    rule: {
      kind,
      tag,
      keywords,
      excludeKeywords,
      text,
      _patched: true,
    },
  };
}

export function validatePatchPayload(raw) {
  if (!raw || typeof raw !== 'object') {
    return { ok: false, official: [], guides: [], rejected: ['补丁根节点必须是 JSON 对象'] };
  }
  const official = [];
  const guides = [];
  const rejected = [];

  for (const item of Array.isArray(raw.official) ? raw.official : []) {
    const r = validateOfficialPatchEntry(item);
    if (r.ok) official.push(r.entry);
    else rejected.push(`官网补丁被拒绝：${r.reason}`);
  }
  for (const item of Array.isArray(raw.guides) ? raw.guides : []) {
    const r = validateGuidePatchRule(item);
    if (r.ok) guides.push(r.rule);
    else rejected.push(`剧本补丁被拒绝：${r.reason}`);
  }

  return { ok: true, official, guides, rejected };
}

/**
 * 合并官方白名单与本地补丁（同 id 覆写，新 id 追加，绝不改动原数组）。
 */
export function mergeOfficialEntries(baseEntries, patchEntries) {
  const list = Array.isArray(baseEntries) ? baseEntries.map((e) => ({ ...e })) : [];
  let added = 0;
  let overridden = 0;
  let rejected = 0;

  for (const raw of Array.isArray(patchEntries) ? patchEntries : []) {
    const v = validateOfficialPatchEntry(raw);
    if (!v.ok) {
      rejected++;
      continue;
    }
    const idx = list.findIndex((e) => e.id === v.entry.id);
    if (idx >= 0) {
      list[idx] = v.entry;
      overridden++;
    } else {
      list.push(v.entry);
      added++;
    }
  }
  return { entries: list, added, overridden, rejected };
}

/**
 * 将补丁关键词剧本安全编译为统一规则（优先于内置同 kind 规则）。
 */
export function compileGuidePatchRules(patchGuides) {
  const compiled = [];
  let rejected = 0;
  for (const raw of Array.isArray(patchGuides) ? patchGuides : []) {
    const v = validateGuidePatchRule(raw);
    if (!v.ok) {
      rejected++;
      continue;
    }
    const { kind, tag, keywords, excludeKeywords, text } = v.rule;
    compiled.push({
      kind,
      tag,
      text,
      _patched: true,
      match(input) {
        const low = String(input || '').toLowerCase();
        if (!keywords.some((k) => low.includes(k))) return false;
        if (excludeKeywords.length && excludeKeywords.some((k) => low.includes(k))) return false;
        return true;
      },
    });
  }
  return { rules: compiled, rejected };
}

/**
 * 构造联网检索防坑统计文案（供前端展示与单测复用）。
 */
export function formatSearchShieldLabel(blockedCount, blockedDomains = []) {
  const n = Number(blockedCount || 0);
  if (!Number.isFinite(n) || n <= 0) return null;
  const cleanDomains = (Array.isArray(blockedDomains) ? blockedDomains : [])
    .map((d) => String(d || '').trim())
    .filter(Boolean)
    .slice(0, 5);
  return {
    text: `已自动拦截 ${n} 个高危下载站/广告站`,
    title: cleanDomains.length
      ? `本次联网检索已过滤高危域名：${cleanDomains.join('、')}`
      : `本次联网检索已自动过滤 ${n} 条广告或高危下载站链接`,
  };
}
