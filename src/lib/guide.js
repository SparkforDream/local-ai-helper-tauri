// ============================================================
// guide.js —— 确定性反诈红线与电脑扫盲急救库
//
// 设计原则：
//   1. 反诈红线（scamGuard）优先级高于一切问答与官网查询，
//      避免在对方正被诱导装远程软件时还把下载地址递过去。
//   2. 话术克制、点到为止：不写「拔网线、长按电源强行关机」等
//      易引发数据损坏或硬件纠纷的激烈物理动作。
//   3. 常见新手误区与 5 大急救剧本全部确定性离线可用，
//      不开模型也能毫秒级给出可执行步骤。
// ============================================================

import { lintTone } from './typo.js';

// ── 供 app.js 实测诊断结果末尾附带的简洁操作提示 ──
export const C_DRIVE_TIPS = [
  '常见清理办法（别下第三方「一键清 C 盘」）：',
  '· 先查微信 / QQ / 钉钉：在软件「设置 → 文件管理」里把聊天文件改存到 D 盘',
  '· 打开系统「设置 → 系统 → 存储 → 存储感知」，安全清临时文件和回收站',
].join('\n');

export const NET_OFFLINE_TIPS = [
  '断网先排查这三步（不用急着重装系统）：',
  '· 路由器断电等 10 秒再插回，同时看笔记本有没有误按 Fn 快捷键关掉 Wi-Fi',
  '· 管理员运行命令行输入 `netsh winsock reset` 后重启电脑',
  '· 如果是刚装系统缺网卡驱动，可用手机插数据线开「USB 网络共享」临时联网下载官方驱动',
].join('\n');

// ============================================================
// 一、反诈红线（最高优先级）
// ============================================================

const SCAM_ACTOR_RE =
  /(客服|百万保障|百万医疗|直播扣费|扣费|取消会员|会员到期|关闭免密|免密支付|银联|征信|公检法|民警|退款客服|理赔|陌生人让我|对方让我)/;

const REMOTE_SIGNAL_RE =
  /(向日葵|todesk|to\s*desk|腾讯会议|屏幕共享|共享屏幕|远程控制|远程协助|识别码|连接码|临时密码|验证码|下载.*软件|装个.*软件)/;

const MILLION_GUARD_RE =
  /(百万保障|百万医疗|直播会员|免密扣费).{0,16}(取消|关闭|扣费|到期|收费|退订|怎么关)/;

const CHEAP_REPAIR_RE =
  /(淘宝|闲鱼|拼多多|网上找人|低价|几块钱|9\.9|一元|1元).{0,14}(远程修|远程装|修电脑|装系统|重装系统|远程清理)/;

const ACTIVE_HIJACK_RE =
  /(鼠标自己动|光标自己动|屏幕自己动|别人控制.*电脑|电脑被.*控制|远程.*黑屏|黑屏.*关不掉|退不出.*远程)/;

/**
 * 反诈与远控风险前置拦截。
 * 命中即返回确定性红牌提醒；普通查官网（如「向日葵官网在哪」）不触发，放行给官网白名单。
 *
 * @param {string} q
 * @returns {{text: string, tag: string, kind: string}|null}
 */
export function scamGuard(q) {
  const t = String(q || '').toLowerCase().trim();
  if (!t) return null;

  if (ACTIVE_HIJACK_RE.test(t)) {
    return {
      kind: 'active_remote_control',
      tag: '安全提醒 · 疑似远控',
      text: [
        '先停下来，不要输入任何银行卡密码、支付密码或短信验证码。',
        '',
        '建议立刻按这三步处理：',
        '1. 直接关闭正在运行的远程软件或会议窗口（如向日葵、ToDesk、腾讯会议）；如果窗口关不掉，按 Ctrl + Shift + Esc 打开任务管理器结束对应程序。',
        '2. 已经和陌生人沟通过资金、验证码或人脸识别的，立刻挂断电话，用手机联系家人或拨打 96110 核实。',
        '3. 确认安全前不要再打开对方发来的链接或安装包。',
      ].join('\n'),
    };
  }

  if ((SCAM_ACTOR_RE.test(t) && REMOTE_SIGNAL_RE.test(t)) || MILLION_GUARD_RE.test(t)) {
    return {
      kind: 'fake_support_remote',
      tag: '安全提醒 · 假客服套路',
      text: [
        '这是高发诈骗套路，先别装软件，也别继续操作。',
        '',
        '1. 微信、抖音、支付宝、银行等正规平台客服，都不会私下要求安装向日葵、ToDesk 或腾讯会议，也不会索要设备识别码、验证码或要求共享屏幕。',
        '2. 所谓「百万保障到期扣费」「误开直播会员」都是常见话术；还没装的直接停手，已经打开远程或会议窗口的直接关闭软件。',
        '3. 拿不准就直接挂断电话问家人，或拨打反诈专线 96110 核实。',
      ].join('\n'),
    };
  }

  if (CHEAP_REPAIR_RE.test(t)) {
    return {
      kind: 'cheap_remote_repair',
      tag: '安全提醒 · 低价远修风险',
      text: [
        '不建议在电商平台找几块钱的陌生人远程修电脑或装系统。',
        '',
        '· 常见套路是低价引流，连上后编造硬盘坏道或严重病毒不断加价',
        '· 远程装机常被塞入盗版激活工具或推广全家桶，甚至存在隐私与账号泄露风险',
        '· 日常卡顿、清空间、重装系统都可以先自己用系统自带功能排查；真需要维修优先找品牌官方售后或熟悉的人',
      ].join('\n'),
    };
  }

  return null;
}

// ============================================================
// 二、高频痛点误区与电脑扫盲急救剧本
// ============================================================

const GUIDE_RULES = [
  // ══════════════════════════════════════════════
  // 二（A）、高频 Windows 报错码与运行库缺失速查
  // ══════════════════════════════════════════════
  {
    kind: 'err_0xc000007b',
    tag: '报错速查 · 0xc000007b',
    re: /0xc000007b|应用程序无法正常启动.*000007b/i,
    text: [
      '报错 `0xc000007b` 通常是 32 位和 64 位运行库混用，或者缺少微软 VC++ / DirectX 运行库。',
      '',
      '按顺序做这三步（别去第三方下载站单独下散装 DLL）：',
      '1. 去微软官方下载并安装最新 VC++ 运行库（`https://learn.microsoft.com/zh-cn/cpp/windows/latest-supported-vc-redist`），把 **x64 和 x86 两个版本都装一遍**。',
      '2. 如果打开的是老游戏，再到微软官网补装 DirectX 最终用户运行库。',
      '3. 装完后重启电脑再打开原软件；如果之前手工往软件目录拷过不明 `.dll`，先把它移走。',
    ].join('\n'),
  },
  {
    kind: 'err_dll_vcredist',
    tag: '报错速查 · VC++ 运行库缺失',
    re: /(vcruntime140|msvcp140|msvcr1[012]0|api-ms-win-crt|ucrtbase|concrt140|vcomp140).*\.?dll|找不到.*vcruntime|缺少.*msvcp/i,
    text: [
      '提示缺少 `vcruntime140.dll`、`msvcp140.dll` 或 `api-ms-win-crt` 等文件，说明电脑缺微软官方 VC++ 运行库。',
      '',
      '· 绝不要去所谓「DLL 下载站」单独下单个 `.dll` 文件，极易带病毒或版本不匹配',
      '· 直接去微软官网安装官方运行库包：`https://learn.microsoft.com/zh-cn/cpp/windows/latest-supported-vc-redist`',
      '· 把 **X64** 和 **X86** 两个安装包都安装完成后重启即可',
    ].join('\n'),
  },
  {
    kind: 'err_dll_directx',
    tag: '报错速查 · DirectX 缺失',
    re: /(d3dx9_\d+|xinput1_3|xaudio2_\d+|d3dcompiler_\d+|d3dx11_\d+).*\.?dll|缺少.*directx|找不到.*d3dx/i,
    text: [
      '提示缺少 `d3dx9`、`xinput1_3.dll`、`d3dcompiler` 等文件，说明运行老游戏或图形软件缺少 DirectX 9/11 经典组件。',
      '',
      '· 不要下第三方「游戏运行库破解合集」或单个散装 DLL',
      '· 直接搜索并下载微软官方「DirectX End-User Runtime Web Installer」（微软 `microsoft.com` 官网），装完重启即可',
    ].join('\n'),
  },
  {
    kind: 'err_0x80070005',
    tag: '报错速查 · 0x80070005 权限不足',
    re: /0x80070005/i,
    text: [
      '错误码 `0x80070005` 的意思是「拒绝访问（权限不足）」，常见于安装软件、系统更新或修改受保护目录。',
      '',
      '按顺序排查：',
      '1. 右键你要运行的安装程序，选「以管理员身份运行」。',
      '2. 如果电脑装了第三方杀毒或安全管家，检查它的「隔离区 / 拦截记录」是不是误拦了该程序。',
      '3. 如果是 Windows 更新报 `0x80070005`，先确认当前登录的是管理员账户，再重启后重试更新。',
    ].join('\n'),
  },
  {
    kind: 'err_windows_update',
    tag: '报错速查 · Windows 更新错误',
    re: /(0x80070002|0x80070422|0x800f081f|0x8007000d|0x8024a105)|windows\s*更新.*(失败|报错|卡住)/i,
    text: [
      '这类错误码多半是 Windows 更新缓存损坏、更新服务被关掉，或系统文件有轻微缺损。',
      '',
      '按这三步稳妥修复：',
      '1. 打开「设置 → 系统 → 疑难解答 → 其他疑难解答 → Windows 更新」，点「运行」让系统自动修。',
      '2. 如果报 `0x80070422`，按 Win + R 输入 `services.msc`，找到「Windows Update」，双击把启动类型改为「手动」并点「启动」。',
      '3. 仍失败时，管理员打开命令提示符依次运行 `DISM /Online /Cleanup-Image /RestoreHealth` 和 `sfc /scannow`，完成后重启再更新。',
    ].join('\n'),
  },
  {
    kind: 'err_printer_share',
    tag: '报错速查 · 共享打印机 0x0000011b / 0x00000709',
    re: /0x0000011b|0x00000709|0x00000bc4|共享打印机.*(连不上|报错|无法连接)/i,
    text: [
      '局域网连共享打印机报 `0x0000011b`、`0x00000709` 或 `0x00000bc4`，是 Windows 安全更新收紧共享打印认证导致的经典问题。',
      '',
      '优先检查这三项：',
      '1. 确认连着打印机的那台主机已开启「文件和打印机共享」，且两台电脑在同一个局域网。',
      '2. 在「设置 → 蓝牙和其他设备 → 打印机和扫描仪」里尝试按打印机主机的 IP 地址添加，而不是只点网上邻居图标。',
      '3. 如果打印机本身支持 Wi-Fi 或网线，直接用打印机自身 IP 走「标准 TCP/IP 端口」添加，比 Windows 共享稳定得多。',
    ].join('\n'),
  },
  {
    kind: 'err_0xc0000142',
    tag: '报错速查 · 0xc0000142 / 0x80004005',
    re: /0xc0000142|0x80004005/i,
    text: [
      '报错 `0xc0000142` 多为程序初始化失败（常见于路径含特殊字符、杀毒拦截或系统组件异常）；`0x80004005` 常见于压缩包损坏、加密解压或权限受阻。',
      '',
      '排查顺序：',
      '1. 如果是解压报错，换用 7-Zip（`7-zip.org`）重新解压，或核对原压缩包有没有下载完整。',
      '2. 把软件放到纯英文路径（例如 `D:\\Tools`）试试，并检查系统安全中心「保护历史记录」是否误隔离了文件。',
      '3. 管理员运行命令提示符执行 `sfc /scannow` 检查系统组件完整性。',
    ].join('\n'),
  },
  {
    kind: 'bsod_specific_code',
    tag: '报错速查 · 常见蓝屏停机码',
    re: /(MEMORY_MANAGEMENT|IRQL_NOT_LESS_OR_EQUAL|CRITICAL_PROCESS_DIED|INACCESSIBLE_BOOT_DEVICE|VIDEO_TDR_FAILURE|DPC_WATCHDOG_VIOLATION|SYSTEM_SERVICE_EXCEPTION|KERNEL_SECURITY_CHECK_FAILURE)/i,
    text: [
      '对照常见蓝屏停机码，可以快速缩小原因范围：',
      '',
      '· `MEMORY_MANAGEMENT`：多与内存条松动、超频/XMP 不稳或内存故障有关；可按 Win + R 运行 `mdsched` 做系统内存诊断。',
      '· `VIDEO_TDR_FAILURE`：显卡驱动卡死或版本冲突；去 NVIDIA / AMD / Intel 官网重新安装稳定版显卡驱动。',
      '· `IRQL_NOT_LESS_OR_EQUAL` / `DPC_WATCHDOG_VIOLATION`：多为新装的网卡/声卡/外设驱动冲突；卸载或回退最近安装的驱动。',
      '· `INACCESSIBLE_BOOT_DEVICE`：系统找不到启动盘；检查 BIOS 里硬盘模式（AHCI/VMD）是否被误改，或排查固态盘接触。',
      '· `CRITICAL_PROCESS_DIED` / `SYSTEM_SERVICE_EXCEPTION`：系统核心文件受损；管理员运行 `sfc /scannow` 与 `DISM /Online /Cleanup-Image /RestoreHealth`。',
    ].join('\n'),
  },
  {
    kind: 'windows_activation',
    tag: '扫盲 · Windows 激活提醒',
    re: /(激活\s*windows|windows\s*未激活|右下角.*激活|kms\s*激活|激活工具)/i,
    text: [
      '右下角出现「激活 Windows」水印先别搜第三方「KMS 激活工具 / 一键永久激活」，这类工具几乎是木马与挖矿程序重灾区。',
      '',
      '先做两步核对：',
      '1. 按 Win + R 输入 `slmgr /xpr` 回车，查看系统当前的真实激活状态。',
      '2. 品牌笔记本和品牌台式机出厂通常自带主板正版数字许可证（多为家庭中文版）；重装时如果选错了专业版就会提示未激活，安装对应的家庭版即可自动联网激活。',
      '3. 也可在「设置 → 系统 → 激活 → 疑难解答」里点击修复或登录绑定过数字许可的微软账号。',
    ].join('\n'),
  },

  // ══════════════════════════════════════════════
  // 二（B）、高频日常电脑卡壳急救剧本
  // ══════════════════════════════════════════════
  {
    kind: 'printer_offline',
    tag: '急救 · 打印机脱机 / 无法打印',
    re: /(打印机.*(脱机|离线|打不出来|无法打印|没反应|卡住|队列)|打印不了|无法打印)/i,
    text: [
      '打印机显示「脱机」或点打印没反应，多数不是硬件坏了，按这四步查：',
      '',
      '1. 先看打印机电源灯、纸盒有没有缺纸/卡纸，USB 线重新拔插一次（或确认无线打印机连在同一个 Wi-Fi）。',
      '2. 打开「设置 → 蓝牙和其他设备 → 打印机和扫描仪」→ 点对应打印机 →「打开打印队列」，把卡住的旧任务全部取消，并确认菜单里没有勾选「脱机使用打印机」。',
      '3. 按 Win + R 输入 `services.msc` 回车，找到「Print Spooler」，右键点「重新启动」。',
      '4. 如果换了电脑或刚重装系统，去惠普/佳能/爱普生官网按型号下原版驱动，别用第三方驱动软件。',
    ].join('\n'),
  },
  {
    kind: 'taskbar_freeze',
    tag: '急救 · 任务栏假死 / 开始菜单打不开',
    re: /(任务栏.*(假死|卡死|点不动|没反应|消失|不见)|开始菜单.*(打不开|点不动|没反应)|桌面.*(卡死|黑屏只有鼠标))/i,
    exclude: /(wifi|wi-fi|无线|网络图标|小喇叭|音量图标|输入法图标)/i,
    text: [
      '任务栏点不动、开始菜单打不开或桌面图标消失，不用立刻强行断电重启，先重启「资源管理器」就能恢复大部分情况：',
      '',
      '1. 同时按 `Ctrl + Shift + Esc` 打开任务管理器（点「详细信息」展开完整列表）。',
      '2. 在「进程」里向下找到「Windows 资源管理器」（黄色文件夹图标）。',
      '3. 选中它，点右下角（或右键）选「重新启动」，屏幕会闪一下，通常 2 秒内任务栏和桌面就会恢复。',
    ].join('\n'),
  },
  {
    kind: 'white_icons',
    tag: '急救 · 桌面图标变白',
    re: /(桌面图标.*(变白|白纸|空白|变成白色|显示异常)|图标.*(变白|白纸|缓存损坏))/i,
    text: [
      '桌面快捷方式全部变成白纸图标，通常是 Windows 图标缓存损坏，软件本身一般还在：',
      '',
      '1. 先双击其中一个图标确认能不能正常打开（如果提示找不到目标，说明软件被卸载或挪走了）。',
      '2. 能打开只是图标发白，打开任务管理器重启「Windows 资源管理器」先试试。',
      '3. 还没恢复，可按 Win + R 输入 `%localappdata%` 回车，删掉隐藏文件 `IconCache.db`（或清空 `Microsoft\\Windows\\Explorer` 下的 `iconcache_*.db`），再重启电脑自动重建。',
    ].join('\n'),
  },
  {
    kind: 'ime_broken',
    tag: '急救 · 输入法打不出中文',
    re: /(输入法.*(打不出中文|切不了|切换不了|没候选框|消失|不见|不能打字)|打不出中文|切换不了中文)/i,
    text: [
      '突然只能打英文或切换不了输入法，按这三步快速恢复：',
      '',
      '1. 按 `Win + 空格` 切换系统输入法，或按一下 `Shift` / `Caps Lock` 确认没误开大写锁定。',
      '2. 如果连打字候选框都不见了，按 `Win + R` 输入 `ctfmon` 回车，重新拉起 Windows 文字输入服务。',
      '3. 打开「设置 → 时间和语言 → 语言和区域 → 中文右侧三个点 → 语言选项」，确认已保留「微软拼音」或其他常用中文输入法。',
    ].join('\n'),
  },
  {
    kind: 'wifi_missing',
    tag: '急救 · Wi-Fi 图标消失 / 连不上无线网',
    re: /(wifi.*(图标.*消失|图标.*不见|找不到了|搜不到|打不开|连不上)|无线网.*(不见|消失|开关没了)|没有\s*wifi\s*选项)/i,
    text: [
      '任务栏里的 Wi-Fi 图标突然不见了，多数是误触快捷键、网卡假死或无线服务未启动：',
      '',
      '1. 先看笔记本键盘上有没有带飞机或天线图标的功能键（配合 `Fn` 键），确认没误开飞行模式或硬件关闭无线。',
      '2. 右键开始按钮 →「设备管理器」→ 展开「网络适配器」：如果无线网卡带向下箭头就右键「启用」；如果带黄色感叹号就右键「卸载设备」（不勾选删除驱动）后重启电脑让系统重新识别。',
      '3. 仍未恢复时，打开「设置 → 网络和 Internet → 高级网络设置 → 网络重置」并重启；急需上网可用手机插数据线开「USB 网络共享」临时联网下官方网卡驱动。',
    ].join('\n'),
  },
  {
    kind: 'usb_issue',
    tag: '急救 · U 盘异常 / 写保护 / 无法弹出',
    re: /(u盘|优盘|移动硬盘).{0,14}(打不开|提示格式化|写保护|读不出来|不识别|无法弹出|安全弹出)/i,
    text: [
      'U 盘插上提示「需要格式化」或打不开，**千万别直接点格式化**，否则里面资料会被抹掉。',
      '',
      '按顺序安全排查：',
      '1. 换一个 USB 接口试试（台式机优先插机箱背后的主板原生接口，避免前置口供电不足）。',
      '2. 提示损坏但里面有重要资料时，可先用管理员命令提示符输入 `chkdsk X: /f`（把 `X:` 换成你的 U 盘盘符）尝试修复文件系统，不要先格式化。',
      '3. 提示「无法安全弹出」时，先关掉打开过 U 盘里文件的 Word / 图片 / 文件夹窗口；如仍被占用，在任务管理器重启「Windows 资源管理器」后再点弹出。',
    ].join('\n'),
  },
  {
    kind: 'file_locked_delete',
    tag: '急救 · 文件被占用删不掉',
    re: /(文件.*(被占用|删不掉|无法删除|已在另一程序中打开)|文件夹.*(被占用|删不掉|无法删除))/i,
    text: [
      '删除普通文件或文件夹时提示「已在另一程序中打开」，不用下载第三方强删工具：',
      '',
      '1. 先确认对应的文档、视频、压缩包窗口已经完全关闭（顺手关闭资源管理器右上角的「预览窗格」）。',
      '2. 按 `Ctrl + Shift + Esc` 打开任务管理器，重启「Windows 资源管理器」后再删一次。',
      '3. 如果还是提示占用，直接重启一次电脑再删除，几乎都能干净删掉。',
    ].join('\n'),
  },
  {
    kind: 'display_scale_rotate',
    tag: '急救 · 屏幕倒了 / 字体发虚 / 缩放异常',
    re: /(屏幕.*(倒了|竖过来了|歪了|旋转|模糊|发虚|太大|太小)|字体.*(发虚|模糊|太小|太大)|分辨率.*(不对|模糊))/i,
    text: [
      '屏幕方向歪了、界面太大太小或字体发虚，全部在系统「显示设置」里就能调正：',
      '',
      '1. 在桌面空白处右键 →「显示设置」。',
      '2. 屏幕倒了：把「显示方向」改回「横向」。',
      '3. 画面发虚或比例怪：把「显示器分辨率」选为后面带 **（推荐）** 的那一项，再把「缩放」调到系统推荐比例（常见为 125% 或 150%）。',
    ].join('\n'),
  },
  {
    kind: 'mic_cam_issue',
    tag: '急救 · 麦克风 / 摄像头没反应',
    re: /(麦克风|话筒|耳机麦|摄像头|相机).{0,12}(没声音|用不了|打不开|黑屏|没反应|没权限|听不到我说话)/i,
    text: [
      '开会或语音时麦克风没声、摄像头黑屏，九成是物理遮挡或 Windows 隐私开关关着：',
      '',
      '1. 先查硬件开关：笔记本摄像头上方常有物理滑盖，键盘上也常有带麦克风/摄像头禁用图标的 `Fn` 快捷键。',
      '2. 打开「设置 → 隐私和安全性 → 麦克风 / 摄像头」，确认总开关和「允许桌面应用访问」都已打开。',
      '3. 进软件自身设置（如腾讯会议、微信）核对输入设备有没有选成正确的麦克风，而不是显示器或虚拟设备。',
    ].join('\n'),
  },
  {
    kind: 'bios_safe_mode',
    tag: '急救 · 开机进 BIOS / 怎么进安全模式',
    re: /(开机.*进\s*bios|一直进\s*bios|怎么进安全模式|进入安全模式|进不去桌面)/i,
    text: [
      '遇到开机自动进 BIOS 或需要进安全模式排查冲突，按以下稳妥步骤来：',
      '',
      '· **开机直接进 BIOS**：先拔掉电脑上所有 U 盘和移动硬盘，按 `F10` 保存退出重启；如果仍反复进 BIOS 且看不到系统硬盘，说明硬盘松动或故障，别乱改 BIOS 里的高级选项。',
      '· **还能进桌面想进安全模式**：按住键盘 `Shift` 键不放，点「开始 → 电源 → 重启」，进入蓝底菜单后依次选「疑难解答 → 高级选项 → 启动设置 → 重启」，再按数字 `4` 即可进安全模式。',
    ].join('\n'),
  },

  // ══════════════════════════════════════════════
  // 二（C）、小白常问「这文件夹 / 进程能不能删？」安全百科
  // ══════════════════════════════════════════════
  {
    kind: 'safe_del_windows_old',
    tag: '安全百科 · Windows.old',
    re: /windows\.old/i,
    text: [
      '`C:\\Windows.old` 是系统升级或重装后留下的旧系统备份（通常在 10 天后会自动清理），占几个 GB 到二十多 GB。',
      '',
      '· 如果当前新系统运行正常且不需要退回旧版本，**可以清理，但不要直接右键手动删除**（会因权限报错删不干净）。',
      '· 正确清法：打开「设置 → 系统 → 存储 → 临时文件」，勾选「以前的 Windows 安装」再点「删除文件」。',
    ].join('\n'),
  },
  {
    kind: 'safe_del_hiberfil',
    tag: '安全百科 · hiberfil.sys 休眠文件',
    re: /hiberfil\.sys|休眠文件.*(能不能删|怎么删|太大)/i,
    text: [
      '`hiberfil.sys` 是 Windows 休眠功能专用的系统文件，体积通常接近内存大小的一半，不能直接右键删除。',
      '',
      '· 如果你平时只用「关机」或「睡眠」、不用「休眠」，可以安全关闭它来腾出几 GB C 盘空间：',
      '· 管理员身份打开命令提示符，输入 `powercfg -h off` 回车即可自动删掉（以后想恢复输入 `powercfg -h on`）。',
    ].join('\n'),
  },
  {
    kind: 'safe_del_pagefile',
    tag: '安全百科 · pagefile.sys 虚拟内存',
    re: /pagefile\.sys|swapfile\.sys|虚拟内存.*(能不能删|可以关吗)/i,
    text: [
      '`pagefile.sys` 是 Windows 虚拟内存文件，用来在物理内存吃紧时兜底，**不要删除，也不建议完全关闭**。',
      '',
      '· 强行关闭虚拟内存容易导致大型软件、游戏或浏览器直接报错闪退。',
      '· 如果 C 盘实在紧张且 D 盘空间大，可以在「系统高级设置 → 性能设置 → 高级 → 虚拟内存」里把它迁移到 D 盘，并由系统自动管理大小。',
    ].join('\n'),
  },
  {
    kind: 'safe_del_system_core',
    tag: '安全百科 · 系统核心目录绝不能手删',
    re: /(system32|winsxs|syswow64|system volume information|\$recycle\.bin).{0,16}(能不能删|可以删吗|太大|怎么清|是什么)/i,
    text: [
      '`System32`、`SysWOW64`、`WinSxS`、`System Volume Information` 和 `$RECYCLE.BIN` 都是 Windows 核心或受保护系统目录，**千万不要手动删除里面的文件**，否则会导致系统无法开机。',
      '',
      '· 如果发现 `WinSxS` 很大，只用系统自带的「存储感知」或在管理员命令行运行 `DISM /Online /Cleanup-Image /StartComponentCleanup` 安全瘦身。',
      '· `$RECYCLE.BIN` 是回收站本体，直接右键桌面「回收站 → 清空回收站」即可。',
    ].join('\n'),
  },
  {
    kind: 'safe_del_appdata',
    tag: '安全百科 · AppData / ProgramData',
    re: /(appdata|programdata).{0,16}(能不能删|可以删吗|太大|怎么清|是什么)/i,
    text: [
      '`AppData` 和 `ProgramData` 存放着你装过的软件配置、登录状态、浏览器书签和缓存，**绝不能整个文件夹删除**，否则大量软件会丢失数据或打不开。',
      '',
      '· 正确减负方式：只把明确不用的旧软件正常卸载，或在对应软件设置里把缓存/聊天文件改存到 D 盘。',
      '· 临时缓存可走「设置 → 系统 → 存储 → 临时文件」由系统安全清理。',
    ].join('\n'),
  },
  {
    kind: 'safe_proc_windows',
    tag: '安全百科 · 常见系统进程辨认',
    re: /(svchost\.exe|svchost|msmpeng\.exe|msmpeng|antimalware service executable|dwm\.exe|explorer\.exe|tiworker\.exe|searchindexer).{0,16}(是什么|病毒吗|能结束吗|占用高|占内存|占cpu)/i,
    text: [
      '这几个都是 Windows 正常自带的系统核心进程，**不是病毒**，不要强行结束或删除：',
      '',
      '· `svchost.exe`：系统服务托管宿主，同时出现几十个是完全正常的。',
      '· `MsMpEng.exe`（Antimalware Service Executable）：Windows 自带防毒实时扫描，偶尔占 CPU/磁盘几分钟后会自动回落。',
      '· `dwm.exe`（桌面窗口管理器）：负责渲染窗口画面，结束会导致屏幕闪黑重启。',
      '· `TiWorker.exe`：Windows 系统更新安装程序，更新完就会自动退下。',
      '· `explorer.exe`：桌面与任务栏本体，卡死时在任务管理器点「重新启动」即可，不要只点结束任务。',
    ].join('\n'),
  },

  {
    kind: 'antivirus_conflict',
    tag: '扫盲 · 杀毒与防打架',
    re: /(360|电脑管家|金山毒霸|毒霸|迈克菲|mcafee|windows\s*defender|杀毒|防毒|安不安全.*管家|装哪个杀毒|要装杀毒|杀毒软件.*打架)/i,
    // 纯问「火绒官网在哪」前面已由 pipeline 接走，这里只处理选型/打架/需不需要装杀毒
    exclude: /(官网|下载|在哪下|哪里下|地址)/,
    text: [
      'Windows 10 / 11 自带的 Windows Defender 平时防毒就够用了，不需要再叠装多个杀毒软件。',
      '',
      '· 同时装 360、腾讯电脑管家、金山毒霸会互相抢资源，反而把电脑拖得很卡',
      '· 如果只是想拦右下角弹窗广告，可以只留系统自带防毒，单配一个「火绒安全」（huorong.cn）',
      '· 已经装了多个管家的，在「设置 → 应用 → 已安装的应用」里只保留一个或全部卸载干净',
    ].join('\n'),
  },
  {
    kind: 'popup_adware',
    tag: '扫盲 · 弹窗与流氓软件',
    re: /(弹窗|弹广告|右下角.*广告|流氓软件|全家桶|卸载不掉|卸不掉|删不掉.*软件|高速下载器|内存占90|高危漏洞.*弹窗)/i,
    text: [
      '碰到「内存占 90%」「发现高危漏洞」这类弹窗别点「一键清理 / 立即加速」，它本身就是捆绑入口。',
      '',
      '清理顽固弹窗和流氓软件可以按这三步：',
      '1. 按 Ctrl + Shift + Esc 打开任务管理器 →「启动应用」，把不认识或不需要的第三方自启项设为禁用。',
      '2. 按 Win + R 输入 `mrt` 回车，运行微软自带的「恶意软件删除工具」快速扫描。',
      '3. 常规卸载不掉的软件，可用 Geek Uninstaller（geekuninstaller.com）彻底卸载并清残留；平时装软件避开几百 KB 的「高速下载器」，安装时一律点「自定义安装」取消附加勾选。',
    ].join('\n'),
  },
  {
    kind: 'elder_guard',
    tag: '扫盲 · 长辈防误装',
    re: /(长辈.*电脑|老人.*电脑|爸妈.*电脑|防误装|防止乱点|标准用户)/i,
    text: [
      '给长辈配电脑，最省心的防误装办法是从权限上隔离：',
      '',
      '1. 打开「设置 → 账户 → 其他用户」，新建一个日常登录账号，账户类型设为「标准用户」（非管理员），自己保留管理员密码。这样点到捆绑安装包会被系统拦住。',
      '2. 常用软件优先从系统自带的 Microsoft Store（微软应用商店）安装，避免搜索引擎点进假官网。',
      '3. 保留系统自带 Windows Defender，需要清静可单配火绒开弹窗拦截。',
    ].join('\n'),
  },
  {
    kind: 'blue_screen',
    tag: '急救 · 蓝屏排查',
    re: /(蓝屏|bsod|停机代码|蓝屏代码|死机蓝屏|重启.*蓝屏)/i,
    text: [
      '突然蓝屏先别慌，偶发一次大概率只是驱动或软件临时冲突，不代表硬件坏了。',
      '',
      '按顺序排查：',
      '1. 第一次蓝屏先正常重启观察；如果最近刚装了新软件、外设或更新了驱动，先卸载或回退。',
      '2. 如果反复蓝屏，用手机拍下屏幕底部的英文「终止代码」（例如 MEMORY_MANAGEMENT、IRQL_NOT_LESS_OR_EQUAL），再发给我一起看。',
      '3. 可以用管理员身份打开命令提示符（CMD），输入 `sfc /scannow` 回车，让系统自动检查并修复受损的系统文件。',
    ].join('\n'),
  },
  {
    kind: 'no_sound',
    tag: '急救 · 没声音排查',
    re: /(没声音|没有声音|听不见声音|静音.*没声|声卡驱动|耳机没声|外放没声|放不出声音|扬声器没声)/i,
    text: [
      '电脑没声音先别急着搜「万能声卡驱动」，多数是输出口或服务设置问题。',
      '',
      '按顺序查这三项：',
      '1. 点任务栏右下角小喇叭，确认没静音，再点音量条右侧箭头，核对输出设备是不是选错了（例如切到了显示器 HDMI）。台式机有线耳机优先插机箱背后的绿色圆孔。',
      '2. 右键小喇叭 →「声音问题疑难解答」，按系统提示跑一遍自动修复。',
      '3. 按 Win + R 输入 `services.msc` 回车，找到「Windows Audio」，确认状态是「正在运行」，不是就右键点「启动」。',
    ].join('\n'),
  },
  {
    kind: 'driver_and_reinstall',
    tag: '扫盲 · 驱动与重装系统',
    re: /(驱动精灵|驱动人生|万能驱动|重装系统|重置此电脑|重置电脑|怎么装系统|做系统盘|u盘装系统)/i,
    text: [
      '装驱动和重装系统尽量走系统自带或硬件官方渠道，别用第三方驱动管家：',
      '',
      '· 驱动：显卡去 NVIDIA（nvidia.cn）或 AMD（amd.com）官网下；主板/声卡/网卡按电脑底壳或机身型号去品牌官网下，不用「驱动精灵 / 驱动人生」。',
      '· 重装系统：系统还能进桌面时，优先用自带「设置 → 系统 → 恢复 → 重置此电脑」（提前备份桌面和 C 盘重要资料）。',
      '· 做纯净 U 盘系统盘：只用微软官方的 MediaCreationTool，不要用带捆绑的一键装机工具或来路不明的 GHO 镜像。',
    ].join('\n'),
  },
  {
    kind: 'c_drive_guide',
    tag: '急救 · C 盘清理指引',
    re: /(微信.*占.*c\s*盘|聊天记录.*迁|c\s*盘.*怎么清|怎么清理\s*c\s*盘|清理\s*c\s*盘|一键清\s*c\s*盘)/i,
    text: [
      'C 盘爆满别下第三方「一键清 C 盘」，容易把系统或软件配置清坏。',
      '',
      '最安全有效的是这三步：',
      '1. 搬走聊天记录（头号元凶）：打开微信「设置 → 文件管理 → 更改」，把文件默认保存位置迁到 D 盘；QQ 和钉钉同理。',
      '2. 开系统自带清理：打开「设置 → 系统 → 存储 → 存储感知」，清理临时文件、旧 Windows 更新缓存和回收站。',
      '3. 也可以直接对我说「C 盘什么最占空间」，我帮你扫一遍非系统大文件夹。',
    ].join('\n'),
  },
];

/**
 * 确定性电脑扫盲与急救知识回答。
 *
 * @param {string} q
 * @returns {{text: string, tag: string, kind: string}|null}
 */
export function guideAnswer(q) {
  const t = String(q || '').trim();
  if (!t) return null;

  for (const rule of GUIDE_RULES) {
    if (!rule.re.test(t)) continue;
    if (rule.exclude && rule.exclude.test(t)) continue;
    return { kind: rule.kind, tag: rule.tag, text: rule.text };
  }
  return null;
}

// ============================================================
// 自测：node src/lib/guide.js
// ============================================================

if (typeof process !== 'undefined' && process.argv?.[1]?.endsWith('guide.js')) {
  const scamCases = [
    ['客服让我下载向日葵关闭百万保障', 'fake_support_remote'],
    ['抖音客服说直播扣费让我开腾讯会议共享屏幕', 'fake_support_remote'],
    ['微信百万保障到期扣费怎么关闭', 'fake_support_remote'],
    ['淘宝9.9远程修电脑靠谱吗', 'cheap_remote_repair'],
    ['闲鱼找人远程装系统安全吗', 'cheap_remote_repair'],
    ['我电脑鼠标自己动好像被别人控制了', 'active_remote_control'],
    // 正常查官网不应被反诈误拦截（应放行给官网白名单并附带反诈提示）
    ['向日葵官网在哪', null],
    ['腾讯会议怎么下载', null],
    ['todesk下载地址', null],
  ];

  const guideCases = [
    ['需要装360还是腾讯电脑管家', 'antivirus_conflict'],
    ['电脑右下角老弹广告怎么关', 'popup_adware'],
    ['有个流氓软件卸载不掉怎么办', 'popup_adware'],
    ['给老人配电脑怎么防误装软件', 'elder_guard'],
    ['电脑突然蓝屏了怎么办', 'blue_screen'],
    ['电脑突然没声音了怎么修', 'no_sound'],
    ['驱动精灵好用吗', 'driver_and_reinstall'],
    ['怎么重装系统最安全', 'driver_and_reinstall'],
    ['怎么清理C盘比较安全', 'c_drive_guide'],
    // 新增：报错码、急救与安全百科
    ['打开游戏提示应用程序无法正常启动0xc000007b怎么办', 'err_0xc000007b'],
    ['缺少vcruntime140.dll怎么解决', 'err_dll_vcredist'],
    ['提示找不到d3dx9_43.dll怎么办', 'err_dll_directx'],
    ['系统更新报错0x80070005', 'err_0x80070005'],
    ['Windows更新失败错误码0x80070422', 'err_windows_update'],
    ['局域网连共享打印机报错0x0000011b', 'err_printer_share'],
    ['软件打不开报错0xc0000142', 'err_0xc0000142'],
    ['蓝屏代码MEMORY_MANAGEMENT怎么修', 'bsod_specific_code'],
    ['右下角提示激活Windows能用KMS激活工具吗', 'windows_activation'],
    ['打印机显示脱机打不出来怎么办', 'printer_offline'],
    ['任务栏卡死点不动了怎么办', 'taskbar_freeze'],
    ['桌面图标全变成白纸了怎么恢复', 'white_icons'],
    ['输入法打不出中文了怎么办', 'ime_broken'],
    ['任务栏的wifi图标突然不见了', 'wifi_missing'],
    ['U盘插上提示格式化怎么办', 'usb_issue'],
    ['文件夹提示被占用删不掉怎么解决', 'file_locked_delete'],
    ['屏幕突然倒了怎么调回来', 'display_scale_rotate'],
    ['腾讯会议摄像头黑屏打不开', 'mic_cam_issue'],
    ['Win11怎么进安全模式', 'bios_safe_mode'],
    ['C盘里的Windows.old能不能删', 'safe_del_windows_old'],
    ['hiberfil.sys占了十几个G能不能删', 'safe_del_hiberfil'],
    ['pagefile.sys可以删吗', 'safe_del_pagefile'],
    ['WinSxS文件夹太大能不能删', 'safe_del_system_core'],
    ['AppData文件夹能不能删', 'safe_del_appdata'],
    ['任务管理器里的MsMpEng.exe是病毒吗占用高', 'safe_proc_windows'],
    // 不该被误抢的普通问题
    ['C盘还剩多少', null],
    ['steam官网在哪', null],
    ['火绒官网在哪', null],
    ['你好', null],
  ];

  let pass = 0;
  let total = 0;
  let toneFail = 0;

  console.log('══ 反诈红线测试 ══\n');
  for (const [q, expectKind] of scamCases) {
    total++;
    const r = scamGuard(q);
    const got = r ? r.kind : null;
    const toneOk = !r || lintTone(r.text).ok;
    const noExtreme = !r || !/(拔网线|拔掉网线|长按电源|强行关机)/.test(r.text);
    const ok = got === expectKind && toneOk && noExtreme;
    if (ok) pass++;
    if (!toneOk) toneFail++;
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${q.padEnd(26)} → ${String(got || '放行').padEnd(22)}`);
    if (!noExtreme) console.log('        ⚠ 含禁用激烈物理动作');
    if (!toneOk) console.log('        ⚠ 语气检查未通过');
  }

  console.log('\n══ 扫盲与急救剧本测试 ══\n');
  for (const [q, expectKind] of guideCases) {
    total++;
    const r = guideAnswer(q);
    const got = r ? r.kind : null;
    const toneOk = !r || lintTone(r.text).ok;
    const ok = got === expectKind && toneOk;
    if (ok) pass++;
    if (!toneOk) toneFail++;
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${q.padEnd(26)} → ${String(got || '放行').padEnd(22)}`);
    if (!toneOk) console.log('        ⚠ 语气检查未通过');
  }

  console.log(`\n${pass}/${total} 通过，语气失败 ${toneFail} 条`);
  if (pass !== total) process.exitCode = 1;
}
