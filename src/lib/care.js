// ============================================================
// care.js —— v0.3.0 关怀与纯逻辑工具（脱敏求助卡 / 报错翻译 / 新功能意图路由）
// 纯函数模块，零 DOM 依赖，供 app.js 与自动化回归脚本共同复用。
// ============================================================

import { GB } from './tiers.js';

export function explainApiError(raw) {
  const s = String(raw || '').trim();
  const low = s.toLowerCase();
  if (!s) return '连接失败，请检查网络和接口设置。';
  if (low.includes('401') || low.includes('unauthorized') || low.includes('invalid_api_key') || low.includes('invalid api key')) {
    return 'API Key 填错或已失效（401）：请重新复制完整密钥再保存，注意前后不要带空格。';
  }
  if (low.includes('402') || low.includes('insufficient') || low.includes('balance') || low.includes('quota')) {
    return '云端账户余额或免费额度不足（402/Quota）：请到对应服务商后台查看剩余额度。';
  }
  if (low.includes('429') || low.includes('rate limit') || low.includes('too many requests')) {
    return '请求太频繁或触发免费档限流（429）：等几秒再试，或换一个模型名。';
  }
  if (low.includes('404') || low.includes('model_not_found') || low.includes('not found')) {
    return '接口地址或模型名不对（404）：建议点上方平台预设按钮重新填入默认地址和模型名。';
  }
  if (low.includes('timed out') || low.includes('timeout') || low.includes('could not resolve') || low.includes('failed to connect')) {
    return '连不上接口服务器（超时或断网）：先确认电脑能正常上网，国内直连优先选智谱 GLM / 硅基流动 / DeepSeek。';
  }
  return s;
}

export function sanitizeUserPaths(text) {
  return String(text ?? '')
    .replace(/([A-Za-z]:\\Users\\)([^\\\s"'`<>|]+)/gi, '$1<用户>')
    .replace(/([A-Za-z]:\/Users\/)([^\/\s"'`<>|]+)/gi, '$1<用户>');
}

export function formatHelpCardText({
  version = '0.4.0',
  profile = null,
  cAudit = null,
  bitlocker = null,
  bloat = null,
  hygiene = null,
  nowStr = new Date().toLocaleString('zh-CN'),
} = {}) {
  const lines = [
    `【本地 AI 助手 v${version} · 脱敏体检求助卡】`,
    `采集时间：${nowStr}`,
  ];
  if (profile && typeof profile === 'object') {
    const env = profile.environment && typeof profile.environment === 'object' ? profile.environment : {};
    const cpu = profile.cpu?.name || '未知 CPU';
    const ramBytes = Number(profile.memory?.totalBytes);
    const ram = Number.isFinite(ramBytes) && ramBytes > 0 ? Math.round(ramBytes / GB) : 0;
    const gpuNames = Array.isArray(profile.gpus)
      ? profile.gpus.map((g) => g && g.name).filter(Boolean).join(' / ') || '未知显卡'
      : '未知显卡';
    lines.push(`系统：Windows ${env.isWin11 ? '11' : '10'} (build ${env.build || '?'})`);
    lines.push(`硬件：${cpu} | 内存 ${ram} GB | 显卡 ${gpuNames}`);
    const diskText = Array.isArray(profile.disks)
      ? profile.disks
        .filter((d) => d && d.letter)
        .map((d) => {
          const freeG = Math.max(0, Math.round((Number(d.freeBytes) || 0) / GB));
          const totalG = Math.max(0, Math.round((Number(d.totalBytes) || 0) / GB));
          return `${d.letter} 剩 ${freeG}G/${totalG}G`;
        })
        .join('；')
      : '';
    if (diskText) lines.push(`硬盘：${diskText}`);
  } else {
    lines.push('硬件：暂未完成采集');
  }

  if (cAudit && cAudit.ok && cAudit.data) {
    const gb = Number(cAudit.data.totalReclaimableGB);
    const safeGb = Number.isFinite(gb) && gb >= 0 ? gb : 0;
    lines.push(`C 盘可安全瘦身：约 ${safeGb} GB${cAudit.data.wechatOnC ? '（微信在 C 盘）' : ''}`);
  }
  if (bitlocker && bitlocker.ok && bitlocker.data) {
    lines.push(`BitLocker 状态：C 盘 ${bitlocker.data.riskWarning ? '已开启加密（注意备份恢复密钥）' : '未开启加密'}`);
  }
  if (bloat && bloat.ok && bloat.data) {
    const n = Number.isFinite(Number(bloat.data.suspectCount)) ? Math.max(0, Number(bloat.data.suspectCount)) : 0;
    const names = Array.isArray(bloat.data.suspectApps)
      ? bloat.data.suspectApps.slice(0, 4).map((a) => a && a.name).filter(Boolean).join('、')
      : '';
    lines.push(`弹窗/全家桶体检：${n === 0 ? '未检出常见全家桶' : `检出 ${n} 处嫌疑项${names ? `（${names}）` : ''}`}`);
  }
  if (hygiene && hygiene.ok && hygiene.data) {
    const w = Number.isFinite(Number(hygiene.data.warningCount)) ? Math.max(0, Number(hygiene.data.warningCount)) : 0;
    const roleText = hygiene.data.inAdminGroup ? '管理员组账户' : '标准账户';
    lines.push(`安全防坑基线：${w === 0 ? `良好（${roleText}）` : `${w} 项待加固（${roleText}）`}`);
  }
  lines.push('（已自动脱敏，不含本机用户名、个人文件夹名与账号密钥）');
  return sanitizeUserPaths(lines.join('\n'));
}

export function matchV03Intent(q) {
  const t = String(q ?? '').toLowerCase();
  if (!t.trim()) return null;
  if (/(求助卡|体检卡|体检摘要|体检报告.*发|发给(家人|子女|儿子|女儿|朋友).*体检)/.test(t)) {
    return 'help_card';
  }
  if (/(c\s*盘.*(瘦身|能清多少|安全清|能腾出|怎么清|清理多少)|算算.*c\s*盘|微信.*占了多少\s*c\s*盘|c\s*盘.*垃圾.*多少)/.test(t)) {
    return 'c_drive_audit';
  }
  if (/(查.*(弹窗|流氓|全家桶)|有没有.*(流氓|全家桶|广告软件)|谁在.*弹窗|电脑老弹广告|右下角.*弹.*查|弹窗溯源)/.test(t)) {
    return 'bloat_audit';
  }
  if (/(查.*(bitlocker|设备加密|加密)|有没有.*(开|开启).*(bitlocker|设备加密|自动加密)|会不?会.*锁盘|检查.*加密)/.test(t)) {
    return 'bitlocker_check';
  }
  return null;
}

export function matchV04Intent(q) {
  const t = String(q ?? '').toLowerCase();
  if (!t.trim()) return null;
  if (/(崩溃日志|蓝屏日志|闪退日志|事件日志|minidump|翻.*(蓝屏|闪退|崩溃)|查.*(蓝屏|闪退|崩溃).*记录|最近.*(蓝屏|闪退|崩溃).*原因)/.test(t)) {
    return 'crash_log';
  }
  if (/(外设体检|查.*外设|设备管理器.*黄叹号|黄叹号.*设备|电脑没声音.*查|没声音.*体检|hdmi.*没声音|打印机.*(队列|卡单|脱机).*查|体检.*(外设|声音|打印机))/.test(t)) {
    return 'peripherals';
  }
  if (/(安全基线|防坑基线|防坑体检|账号权限.*体检|管理员裸奔|查.*安全基线|电脑防护.*体检)/.test(t)) {
    return 'hygiene_check';
  }
  return null;
}
