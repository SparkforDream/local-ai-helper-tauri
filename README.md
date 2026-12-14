<div align="center">

<img src="src-tauri/icons/128x128.png" width="72" alt="本地 AI 助手 logo" />

<h1>本地 AI 助手（Local AI Helper）</h1>

<p><b>面向电脑新手与长辈的 Windows 轻量级受控桌面 Agent</b></p>

<p>
  <a href="https://github.com/SparkforDream/local-ai-helper-tauri/releases/latest"><img src="https://img.shields.io/github/v/release/SparkforDream/local-ai-helper-tauri?style=flat-square&label=Release&color=0078D4" alt="Latest Release" /></a>
  <a href="https://github.com/SparkforDream/local-ai-helper-tauri/releases"><img src="https://img.shields.io/github/downloads/SparkforDream/local-ai-helper-tauri/total?style=flat-square&label=Downloads&color=2ea44f" alt="Downloads" /></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/Core-Rust-b7410e?style=flat-square&logo=rust&logoColor=white" alt="Rust Core" />
  <img src="https://img.shields.io/badge/Desktop-Tauri%20v2-24c8db?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/Stage-Early%20Alpha-f59e0b?style=flat-square" alt="Early Stage" />
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0-blue?style=flat-square" alt="AGPL-3.0 License" /></a>
  <a href="https://space.bilibili.com/178820690"><img src="https://img.shields.io/badge/Bilibili-Space-00A1D6?style=flat-square&logo=bilibili&logoColor=white" alt="Bilibili 主页" /></a>
</p>

<p>
  <a href="#下载与安装">下载安装</a> ·
  <a href="#为什么需要本地-ai-助手">核心场景</a> ·
  <a href="#核心能力模块">核心能力</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#安全设计">安全设计</a> ·
  <a href="#模型与联网模式">模型与联网</a> ·
  <a href="#开发者与本地构建">源码与构建</a>
</p>

<br />

<img src="docs/assets/hero-home.webp" alt="本地 AI 助手桌面界面预览" width="920" />

<p><sub>轻量 Windows 桌面端（约 15 MB 安装包）· 支持浅色 / 深色双主题与长辈极简模式 · 早期开发阶段，欢迎提 Issue 反馈</sub></p>

</div>

---

## 为什么需要本地 AI 助手

普通人、电脑新手和长辈在日常使用 Windows 电脑时，经常踩中同一批反复发生的坑：

- **搜软件极易下到假官网与流氓全家桶**：在搜索引擎搜常见软件，稍微拼错一个字母就容易点进仿冒站或“高速下载器”，装完多出一堆弹窗与捆绑软件。
- **「电脑很卡」却看不懂真正瓶颈**：打开任务管理器看到一排英文进程无从下手，盲目下载所谓的“一键加速 / 一键清 C 盘”，反而拖慢系统或误删资料。
- **普通大模型聊天框只会“纸上谈兵”**：它看不到本机真实的内存、C 盘与进程状态，不仅容易给出一长串看不懂的命令，还可能编造不存在的官网链接。
- **全自动放权给 Agent 风险太高**：让本地小模型直接接管命令行或无确认改文件，对新手电脑来说风险不可控。

**本地 AI 助手**是一个**有边界、讲人话的受控桌面 Agent**，围绕 **确定性优先、只读体检、操作前弹窗确认、不编造不越权** 四项原则构建：能用代码查清的直接读真实机器数据给结论；涉及下载与改文件必须说明后果、经本人点头再执行。

> **早期版本说明**：本项目目前仍处于早期开发阶段（`v0.3.0`），能力覆盖和细节体验都在持续迭代中。如果在使用中遇到 Bug、误判或希望补充的常见软件官网与排查场景，欢迎直接提交 [Issue](https://github.com/SparkforDream/local-ai-helper-tauri/issues)。

**作者 B 站主页**：项目演示视频与后续更新动态同步发布在 [B 站个人主页（space.bilibili.com/178820690）](https://space.bilibili.com/178820690)，欢迎关注交流。

---

## 下载与安装

支持 **Windows 10 / 11 (x64)**，内置中文安装向导，默认安装到当前用户目录（免管理员权限），支持从 Windows 设置标准卸载。

| 下载渠道 | 文件 / 入口 | 说明 |
| --- | --- | --- |
| **GitHub Releases（推荐）** | [**`LocalAIHelper_0.3.0_x64-setup.exe`**](https://github.com/SparkforDream/local-ai-helper-tauri/releases/latest) | 约 15 MB 单文件安装程序，内置精简版 Vulkan `llama-server` 推理引擎，Release 页面附完整 SHA-256 校验值 |
| **国内直下镜像（蓝奏云）** | [**蓝奏云下载链接**](https://wwblz.lanzouu.com/b01i61inji)（提取码：`11`） | 浏览器直接下载，无客户端捆绑、不限速 |
| **发行版源码包** | [**`code.zip`**](https://github.com/SparkforDream/local-ai-helper-tauri/releases/latest) | 对应 `v0.3.0` 标签的完整源码快照，支持本地复现与自行编译 |

> **关于 Windows SmartScreen 提示**：由于个人开源安装包暂未购买商业代码签名证书，首次运行安装程序时 Windows 可能弹出「Windows 已保护你的电脑」拦截框；点击 **更多信息 → 仍要运行** 即可正常安装，也可拉取本仓库源码自行编译验证。

---

## 机制对比

| 维度 | 传统电脑管家 / 通用大模型聊天框 | 本地 AI 助手（受控桌面 Agent） |
| --- | --- | --- |
| **排查电脑卡顿** | 聊天框看不到本机真实状态；管家常推“一键清理 / 付费加速” | 约 585ms 只读采集硬件与五项卡顿硬指标，直接指出占内存进程与 C 盘大目录 |
| **找正版软件** | 搜索引擎充斥仿冒站与捆绑下载器；大模型偶尔编造网址 | 内置经实测核验的官网白名单与拼写容错，直接给正版入口与避坑提醒 |
| **下载与安装** | 点错按钮易装进全家桶；无完整性核验 | 常见软件支持四步安全编排：探测已装 → HTTPS 下载 → 体积与签名核验 → 确认后安装 |
| **Agent 动作边界** | 聊天框无法查本机；无约束 Agent 存在误删系统文件风险 | 模型只负责拆解步骤，Rust 后端硬编码拦截高危指令，默认每步弹窗写明后果再执行 |
| **离线与低配可用性** | 纯云端工具断网失效；本地大模型常在低配机直接报错 | 不配模型也可完整使用纯规则排查与体检；按真实显存自动分五档，低配给网页版引导 |
| **隐私与轻量体验** | 账号体系复杂、常驻后台推送弹窗 | 无账号、无广告、无遥测；退出自动清理托管进程，所有系统采集静默无黑框 |

---

## 核心能力模块

| 能力模块 | 解决的痛点 | 核心机制与安全边界 |
| --- | --- | --- |
| **官网白名单与拼写容错** | 搜软件拼错字母误进李鬼站、踩捆绑安装包 | 内置经 HTTP 实测核验的常见软件官网白名单，结合编辑距离与中文变体容错；直接给出正版地址与常见避坑提示，不复述错字、不说教 |
| **只读硬件与卡顿体检** | 看不懂硬件配置，搞不清电脑到底卡在内存、C 盘、自启动还是硬盘老化 | 绕过 Windows WMI `AdapterRAM` 4GB 溢出与核显共享内存虚高（`nvidia-smi` → 注册表 `qwMemorySize` → WMI 三级取值）；按内存空闲、C 盘余量、磁盘响应、磁盘忙度、CPU 降频五项硬阈值判因，并支持只读测算 C 盘可安全瘦身空间（微信/QQ/休眠/旧系统/大安装包）、审计流氓弹窗与计划任务、免管理员查 BitLocker 设备加密、查开机自启动、硬盘 SMART 健康与电池损耗 |
| **四步安全安装编排** | 找不到官方下载按钮、不知道电脑是否已装过 | 支持 7-Zip、Steam、火绒安全、Everything、微信 5 款常见软件，执行「探测已装 → HTTPS 官网下载 → 体积与数字签名核验 → 本人确认后安装与启动核验」 |
| **受控 Agent 与权限制动** | 既想让 AI 帮查本机状态，又怕模型幻觉乱删文件 | 采用「模型拆待办 → Rust 权限制动 → 观察回喂 → 审计记录」闭环；纯咨询类问题自动屏蔽写操作；硬编码禁止格式化、强制递归删目录、关闭系统防护等高危操作 |
| **四档分级联网检索** | 遇到冷门报错码或新软件，本地规则与小模型知识过时 | 支持关闭 / 内置免 Key（微软官方技术库 + 必应国内）/ 博查 / Tavily；内置强制安全过滤器屏蔽下载站、高危后缀与捆绑词，回答附可点击来源标签，断网静默降级 |
| **新手应急、报错与防误删指引** | 遇到报错码、缺 DLL、打印机脱机或系统目录不知能否删除 | 内置报错码速查（`0xc000007b`、`0x80070005`、缺 DLL、常见蓝屏）、BitLocker 48 位恢复密钥找回、微信/QQ 搬家与文件过期、打开方式被劫持、长辈标准账户防线及系统目录防误删百科，支持一键复制脱敏体检求助卡发给家人 |
| **硬件五档匹配与模型托管** | 不知道自己电脑能跑多大本地模型，配环境门槛高 | 扣除驱动预留后按真实可用显存 / 内存自动划五档；支持一键断点续传下载魔搭镜像或导入本地 `.gguf`，内置 Vulkan `llama-server` 自动托管启停 |

---

## 界面预览

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/preview-chat.webp" alt="快捷场景卡片与对话界面" />
      <br />
      <sub><b>快捷问题卡片与清晰对话</b>：空状态提供常见排查入口，支持自动增高输入框、流式中断与大字模式</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/preview-official.webp" alt="官网白名单与拼写容错" />
      <br />
      <sub><b>正版官网与拼写容错</b>：直接给出核验过的官网入口与避坑提醒，不编造链接、不居高临下说教</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/preview-review.webp" alt="受控 Agent 请求审查弹窗" />
      <br />
      <sub><b>受控 Agent 审查确认</b>：涉及非只读步骤前弹出审查框，逐项写清具体后果，本人点头才执行</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/preview-tier.webp" alt="硬件档位匹配与本地模型引导" />
      <br />
      <sub><b>只读硬件档位与模型引导</b>：自动读取真实显卡与内存划分档位，高配可跑本地模型、低配给网页版引导</sub>
    </td>
  </tr>
</table>

---

## 安全设计

1. **确定性能力优先，大模型不瞎猜**：硬件采集、五项卡顿判因、大目录扫描、网络自检与内置官网查询均由 Rust / 前端确定性代码直接给出实测结果；口语化提问经 GBNF 语法约束与零温度分诊台优先路由回确定性能力。
2. **默认「请求审查」与高危指令硬封锁**：Agent 涉及文件写入或系统变更时默认逐项弹窗并展示硬编码的一句话后果；纯“能不能删”类咨询自动拦下修改步骤；系统提示词与后端代码双重禁止 `rd /s`、`del /f /s`、`format`、`diskpart`、`bcdedit`、`reg delete` 及关闭 Defender / UAC。
3. **凭据纯本地隔离，绝不进命令行参数**：自定义 API Key 与联网检索 Key 仅保存在本机 `%LOCALAPPDATA%\local-ai-helper\`，设置页只回显脱敏掩码；所有网络请求由 Rust 后端通过 `stdin` 传给系统 `curl.exe`，不会暴露在进程 `argv` 中。
4. **静默执行与零残留退出**：Windows PowerShell 5.1 / 7 双兼容，子进程统一启用 `CREATE_NO_WINDOW` 避免黑框闪烁；授权目录白名单与操作审计记录均可在设置页查看；退出主窗口时自动清理托管的 `llama-server` 进程。

---

## 模型与联网模式

在左下角 **设置** 中可随时按需切换，默认零配置开箱即用：

| 推理模式 | 说明 | 适用场景 |
| --- | --- | --- |
| **关闭（纯规则）** | 不调用任何模型，仍可使用硬件体检、卡顿定位、大目录扫描、网络自检、内置官网查询与安装编排 | 默认模式，零配置、低配电脑也能秒开 |
| **本地模型** | 自动托管内置 Vulkan `llama-server`（`127.0.0.1:18090`），支持断点续传下载或导入已有 `.gguf` | 有一定显存 / 内存、偏好完全离线对话 |
| **自定义 API** | 支持任意 OpenAI 兼容接口，内置 DeepSeek、MiniMax、智谱 GLM、硅基流动、OpenAI 预设与连通测试 | 希望获得更强开放问答，或由子女帮长辈配好接口 |

- **联网检索四档**：`关闭` / `内置免 Key（默认，微软官方库 + 必应国内，强制过滤下载站与广告）` / `博查` / `Tavily`。
- **适老与易用细节**：设置页支持一键切换「长辈极简模式」（放大字阶、隐藏技术参数、首页提供 6 张大白话一键体检与发给家人求助卡）、「标准 / 大字（16px）」、「浅色 / 深色」主题与手动检查更新（永不自动弹窗）；低配网页引导页支持一键填入智谱 GLM、硅基流动、DeepSeek 云端预设。

---

## 开发者与本地构建

桌面端与后端使用 **Rust + Tauri 2.x**（零额外网络 crate，直接复用 Windows 原生 `curl.exe` 与 PowerShell）；前端使用**原生 HTML / CSS / ES Module JS**（零打包器、零前端框架依赖）。

<details>
<summary><b>展开查看：源码目录结构</b></summary>

```text
local-ai-helper-tauri/
├── assets/
│   ├── hardware.ps1          # 只读硬件采集脚本（UTF-8 BOM，兼容 PowerShell 5.1 / 7）
│   ├── official.yaml         # 常见软件官网白名单与黑名单源数据
│   └── runtime/              # 打包用内置 Vulkan llama-server（不入 Git）
├── docs/
│   └── assets/               # README 界面预览图（WebP）
├── scripts/
│   ├── build-knowledge.mjs   # YAML → src/lib/official.data.js 生成脚本
│   └── verify-all.mjs        # 五层全量自动化回归验收脚本（27 项检查）
├── src/                      # 原生前端（首页 / 档位 / 网页引导 / 对话 / 硬件详情 / 设置）
│   ├── index.html
│   ├── app.js
│   ├── lib/                  # api / care / pipeline / trust / typo / guide / format / tiers / social / delay / mock
│   └── styles/               # base / layout / pages
└── src-tauri/
    ├── tauri.conf.json
    ├── capabilities/default.json
    ├── nsis/installer.nsi    # 自定义中文 NSIS 安装模板（ASCII 路径防异常）
    └── src/
        ├── lib.rs            # Tauri 命令注册与退出清理
        ├── llm.rs            # 统一 OpenAI 兼容层（SSE 流式、思考链拆分与主动中断）
        ├── triage.rs         # 小模型 GBNF 约束分诊台
        ├── agent.rs          # 受控待办规划、权限制动、纯咨询拦截与操作审计
        ├── search.rs         # 四档分级联网检索与下载站安全过滤器
        ├── download.rs       # 魔搭断点续传下载器、源切换与本地 .gguf 导入
        ├── runtime.rs        # 内置 llama-server 托管启停
        ├── history.rs        # 多会话本地持久化
        └── capability/       # 确定性能力集（hw / proc / fs / net / sys / recipe / detect / flow）
```

</details>

<details>
<summary><b>展开查看：从源码构建、打包与运行测试</b></summary>

**环境要求**：Windows 10 / 11 (x64)、Rust 工具链（1.77.2+）、Tauri CLI 2.x、Node.js（用于重新生成白名单数据与前端模块自测）。打包内置推理引擎前需将 Vulkan 版 `llama-server.exe` 及依赖 DLL 放入 `assets/runtime/`。

```powershell
# 1. 运行五层全量回归验收（推荐，含 Rust 76 项单测 / JS 自测 / 只读冒烟 / 无头浏览器 UI 遍历）
node scripts\verify-all.mjs

# 2. 单独运行 Rust 单元测试（76 项通过，2 项只读/联网烟雾测试默认忽略）
cargo test --manifest-path src-tauri\Cargo.toml

# 3. 更新官网白名单生成文件（修改 assets/official.yaml 后执行）
node scripts\build-knowledge.mjs

# 4. 运行前端模块自测
node src\lib\trust.js
node src\lib\typo.js
node src\lib\pipeline.js
node src\lib\guide.js
node src\lib\format.js
node src\lib\social.js
node src\lib\delay.js

# 5. 构建 Debug 桌面程序
cargo build --manifest-path src-tauri\Cargo.toml

# 6. 构建 Release 与 NSIS 中文一键安装程序
cargo tauri build --bundles nsis
```

</details>

---

## 版本记录

- **[`v0.3.0`](https://github.com/SparkforDream/local-ai-helper-tauri/releases/tag/v0.3.0)**：新增 C 盘安全瘦身算账、流氓弹窗与计划任务溯源、免管理员 BitLocker 自动加密预警 3 项只读体检；新增「长辈极简模式」6 卡一键首页与一键复制脱敏体检求助卡；新增设置页手动检查更新（永不自动弹窗）与低配页云端 API 预设直达；补齐 BitLocker 密钥、微信搬家过期、打开方式劫持与长辈标准账户防线 4 类离线急救指南。
- **[`v0.2.0`](https://github.com/SparkforDream/local-ai-helper-tauri/releases/tag/v0.2.0)**：新增开机自启动、硬盘 SMART 健康与电池损耗 3 项只读体检；大幅扩充打印机驱动、品牌电脑官网、输入法、网盘、效率与学术工具正版官网库；新增 25 类常见报错码、应急排查与系统目录防误删离线指南；四步安全安装扩充至 5 款（新增火绒安全、Everything、微信）；同步升级为 GNU AGPL-3.0 协议。
- **[`v0.1.0`](https://github.com/SparkforDream/local-ai-helper-tauri/releases/tag/v0.1.0)**：首个公开发行版，包含只读硬件与五项卡顿体检、内置官网白名单与拼写容错、四步安全安装编排、受控 Agent 权限制动、四档分级联网检索、大字模式与流式中断，以及兼容 Windows PowerShell 5.1 的 NSIS 单文件中文安装包。

> 本项目仍在早期持续迭代中，欢迎在 [Issues](https://github.com/SparkforDream/local-ai-helper-tauri/issues) 中反馈问题、补充常见软件官网或提出改进建议。

## License

本项目采用 [GNU Affero General Public License v3.0 (AGPL-3.0)](./LICENSE) 开源协议（Copyright © 2026 SparkforDream）。任何修改后的二次分发或联网部署，均须公开对应完整源码、保留原作者版权声明并沿用 AGPL-3.0 协议。
