# 产品需求文档 (PRD)：LANSwift（Windows 局域网极速迁移工具）

## 1. 项目概述

### 1.1 产品定位
一款面向 Windows 用户的现代开源局域网数据迁移工具。结合 **LocalSend 的零配置易用性** 与 **Windows 原生 SMB + Robocopy 的极限吞吐性能**，解决换机时无移动硬盘、海量小文件传输慢、手动配置共享权限繁琐的痛点。

### 1.2 核心目标
* **零配置连接**：同一局域网下双端自动发现，一键配对，无需手动输入 IP 或配置共享。
* **极致速度**：底层走 Windows SMB 3.x + `robocopy` 多线程，支持断点续传与海量小文件高速拷贝。
* **安全无残留**：自动创建一次性临时本地账号与共享目录，传输结束或异常退出时自动销毁清理。
* **现代 UI**：直观的实时速度曲线、全局进度条、剩余时间（ETA）与失败文件重试列表。

---

## 2. 技术栈与 macOS 开发约束（Agent 必读）

由于开发环境为 **macOS**，目标运行环境为 **Windows 10/11 (x86_64)**，开发时必须严格遵守以下架构规范：

| 模块 | 选型 | 说明 |
| :--- | :--- | :--- |
| **桌面框架** | **Tauri v2** | 安装包极小，原生调用 Rust 后端 |
| **后端语言** | **Rust (Edition 2021)** | 负责局域网发现、控制面通信、系统调用与进程管理 |
| **前端界面** | **React + TypeScript + Tailwind CSS** | 现代扁平化风格，支持暗黑模式 |
| **构建与分发** | **GitHub Actions (windows-latest)** | 在 macOS 本地开发测试，通过 CI 自动编译 `.exe` / `.msi` |

### 关键架构约束：平台抽象层（Platform Abstraction）
**不得**在核心业务逻辑中直接硬编码 Windows 命令。必须定义 Rust Trait，并通过条件编译隔离平台实现：
* `#[cfg(target_os = "windows")]`：真实实现（调用 PowerShell / Win32 API 创建 SMB 共享、拉起 `robocopy.exe`）。
* `#[cfg(not(target_os = "windows"))]`：**macOS 开发 Mock 实现**（模拟发现设备、模拟文件扫描、模拟进度流与速度波动），确保在 macOS 上运行 `cargo tauri dev` 时可以完整联调所有 UI 和状态机。

---

## 3. 核心业务流程

软件分为两个角色，启动后用户在首页选择 **“我是旧电脑（发送端）”** 或 **“我是新电脑（接收端）”**：

1. **设备发现**：双端启动后，通过局域网 UDP 广播（或 mDNS）互相发现，展示设备名、局域网 IP 和在线状态。
2. **配对握手**：接收端点击旧电脑发起连接，旧电脑弹窗显示 6 位随机配对码；接收端输入配对码完成 TLS/HTTP 控制面握手，获取会话 Token。
3. **选择迁移内容**：旧电脑端勾选要迁移的文件夹（支持智能预设 + 自定义目录 + 排除规则）。
4. **自动准备共享（旧电脑端）**：
   * 旧电脑请求 UAC 管理员权限。
   * 自动创建一个随机密码的临时本地受限用户（如 `LANSwift_Temp_XXXX`）。
   * 将选中的目录通过 SMB 仅共享给该临时用户（只读权限），并放行 Windows 防火墙 SMB 端口。
   * 通过控制面加密接口将共享路径、临时账号、临时密码及文件总大小发送给新电脑。
5. **极速拉取（新电脑端）**：
   * 新电脑使用收到的凭据挂载 SMB 共享（`net use` 或 Win32 `WNetAddConnection2`）。
   * 后台静默拉起 `robocopy.exe` 执行多线程拷贝，实时解析标准输出，通过 Tauri Event 推送给前端渲染进度条与速度曲线。
6. **安全清理（双端）**：
   * 传输完成或用户点击取消后，新电脑断开 SMB 挂载，通知旧电脑。
   * 旧电脑自动移除 SMB 共享、删除临时本地用户、恢复防火墙规则。

---

## 4. 功能需求拆解

### 模块 A：局域网发现与控制面通信
* **服务发现**：使用 `mdns-sd` 或原生 `tokio::net::UdpSocket` 在固定端口（如 `48555`）广播设备信息（`device_id`, `hostname`, `ip`, `role`, `version`）。
* **控制面 API**：内嵌轻量级 `axum` HTTP 服务，提供以下接口：
  * `POST /api/pair/request`：发起配对，触发旧电脑生成 6 位 PIN 码。
  * `POST /api/pair/verify`：校验 PIN 码，返回一次性 `session_token`。
  * `GET /api/transfer/manifest`：获取待迁移目录列表、总文件数、总字节数及临时 SMB 凭据。
  * `POST /api/transfer/finish`：通知旧电脑执行资源清理。

### 模块 B：Windows SMB 自动化管理（仅发送端）
* **权限检测**：启动发送流程前检测当前进程是否具备管理员权限，若无则提示提权重启。
* **创建临时环境**：
  * 生成 16 位高强度随机密码。
  * 创建临时用户（禁止交互式登录，仅用于网络访问）。
  * 调用 PowerShell `New-SmbShare` 仅赋予该临时用户 `Read` 权限。
* **异常兜底与自愈**：
  * 在本地持久化记录已创建的临时用户名和共享名（如写入 `state.json`）。
  * 监听进程退出信号（Drop / Ctrl-C）执行清理；若发生断电或强制杀进程，下次启动软件时自动检测 `state.json` 并清理残留账号与共享。

### 模块 C：Robocopy 引擎封装与进度解析（仅接收端）
* **预扫描（Pre-scan）**：在正式传输前，旧电脑使用 Rust `walkdir` 或 `jwalk` 并发统计总文件数和总字节数，解决 Robocopy 本身不提供全局总进度的问题。
* **推荐参数组合**：
  ```text
  robocopy <源SMB路径> <本地目标路径> /E /MT:16 /R:2 /W:3 /BYTES /NP /NFL /NDL /UNILOG+:transfer.log
  ```
  *注：开发时需根据实际解析需求调整 `/BYTES`、`/NC`、`/NS` 等输出标志，或结合 `/LOG` 与 stdout 实时流精确计算已完成字节数与瞬时速度。*
* **编码处理（关键）**：中文版 Windows 下 `robocopy` 默认输出为 **GBK (CP936)**，Rust 必须使用 `encoding_rs` 将 stdout 字节流解码为 UTF-8，防止中文路径乱码或解析崩溃。
* **失败收集**：解析失败或被占用的文件列表，传输结束后在 UI 中展示，支持一键重试失败项。

### 模块 D：前端 UI 与智能预设
* **首页**：双卡片选择（发送端 / 接收端）+ 局域网设备扫描列表。
* **智能预设面板（发送端）**：自动探测并列出常用路径：
  * 系统目录：桌面、文档、下载、图片、视频。
  * 常见应用数据：微信（`WeChat Files`）、QQ（`Tencent Files`）默认路径。
  * 智能过滤开关（默认开启）：跳过 `node_modules`、`.git`、`target`、`__pycache__`、`$RECYCLE.BIN`、`System Volume Information`。
* **传输监控面板（接收端）**：
  * 顶部：总进度条、已传输/总大小、瞬时速度（MB/s）、预计剩余时间（ETA）。
  * 中部：实时速度折线图（最近 60 秒）。
  * 底部：当前正在处理的文件名、可折叠的实时日志与错误列表、取消/暂停按钮。

---

## 5. 推荐项目目录结构

```text
lanswift/
├── .github/
│   └── workflows/
│       └── build-windows.yml    # GitHub Actions 自动编译 Windows 安装包
├── src/                         # React + TypeScript 前端
│   ├── components/
│   ├── pages/                   # Home, SenderSetup, ReceiverMonitor
│   └── hooks/                   # Tauri event 监听与状态管理
├── src-tauri/
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs
│       ├── commands.rs          # Tauri IPC 命令入口
│       ├── discovery.rs         # UDP/mDNS 局域网发现
│       ├── server.rs            # Axum 控制面 HTTP 服务
│       ├── platform/
│       │   ├── mod.rs           # SmbManager & TransferEngine Trait 定义
│       │   ├── windows.rs       # Windows 真实实现 (SMB + Robocopy)
│       │   └── mock.rs          # macOS/Linux 调试用 Mock 实现
│       └── parser.rs            # Robocopy 输出解析与 GBK 解码
└── LANSwift_PRD.md
```

---

## 6. 分阶段开发里程碑（供 Agent 逐步执行）

* **Milestone 1：项目脚手架与 Mock 联调（macOS 本地）**
  * 初始化 Tauri v2 + React + Tailwind 项目。
  * 完成 `platform::mod` 的 Trait 定义与 `mock.rs` 实现。
  * 完成全部前端页面，确保在 macOS 上可跑通“发现 → 配对 → 选目录 → 模拟传输进度 → 完成”全流程。
* **Milestone 2：局域网发现与控制面通信**
  * 实现真实的 UDP 广播发现与 Axum 控制面配对、Token 鉴权和 Manifest 交换。
  * 在 macOS 上启动两个实例（或配合局域网内另一台设备）验证双端通信。
* **Milestone 3：Windows 平台层实现**
  * 编写 `platform/windows.rs`：临时用户与 SMB 共享创建/销毁、持久化残留清理、`net use` 挂载。
  * 编写 `parser.rs`：Robocopy 进程拉起、GBK 解码、进度/速度/错误解析及单元测试（使用真实 Robocopy 中文/英文输出样本作为测试夹具）。
* **Milestone 4：CI/CD 与真机验证**
  * 配置 `.github/workflows/build-windows.yml`，推送代码自动产出 Windows `.exe` / `.msi`。
  * 在真实 Windows 10/11 环境下完成局域网迁移压测与权限清理验证。


---

## 7. 工程加固设计说明

为确保在真实 Windows 10/11 环境和 macOS 开发联调环境下稳定运行，实现中对原 PRD 补充以下关键工程加固设计：

1. **SMB 共享权限 + NTFS ACL 双层闭环与 Write-Ahead 自愈日志**
   * 发送端新建临时账号 `LANSwift_XXXX` 后，除 `New-SmbShare -ReadAccess` 外，同步通过 `icacls <path> /grant:r <user>:(OI)(CI)(RX) /Q` 授予选中目录的只读 NTFS ACL（解决 `C:\Users\<user>\Desktop` 等个人目录拒绝新本地账号访问的 `ERROR 5` 问题）。
   * 所有将要创建的资源（`temp_username`、`share_names`、`acl_paths`、`firewall_rule_name`）均在创建前预先写入 `%LOCALAPPDATA%\LANSwift\state.json`。无论正常结束、用户取消、进程信号中断或下次启动自愈，均按 `移除共享 -> 撤销 NTFS ACL -> 删除防火墙规则 -> 删除临时账号` 顺序彻底清理。
2. **Robocopy 参数与多编码输出解析**
   * 实际执行参数采用 `/E /MT:16 /R:2 /W:3 /BYTES /NP /NC /NDL /NJH /NJS /XJ`（不使用 `/NFL` 以保留文件名进度；`/XJ` 防止 Windows 目录联接点死循环；暂停后恢复使用 `/XO` 跳过已完成的较旧/同大小文件实现增量续传）。
   * `parser.rs` 自动识别 UTF-16LE（BOM / 启发式）、UTF-8 与中文 Windows 默认 **GBK (CP936)**，支持中英文 Robocopy 输出与多行 `ERROR / 错误` 块解析。
3. **控制面安全：PIN HMAC 鉴权 + AES-256-GCM 凭据加密**
   * 6 位 PIN 码不直接在网络中明文传输：接收端先请求 `pair_id` 与随机盐 `salt_hex`，提交 `HMAC-SHA256(SHA256(pin:salt), pair_id:device_id)` 进行校验，超过 5 次失败自动作废当前配对会话。
   * 校验通过后双方基于 `pin + salt + session_token` 派生 256 位会话密钥，通过 `AES-256-GCM` 加密传输 `SmbCredentials`（临时账号、16 位随机密码、共享列表）。密码通过环境变量 `LANSWIFT_TMP_PWD` 注入 PowerShell，不出现在命令行参数中。
4. **多网卡局域网发现与手动连接兜底**
   * `discovery.rs` 过滤 `utun` / `docker` / `veth` / `awdl` / `llw` 等虚拟网卡，优先选择真实局域网 IPv4 子网广播并兼容 `255.255.255.255`；支持通过 `LANSWIFT_PORT` / `LANSWIFT_UDP_PORT` 在同一台 macOS 上启动双实例联调，并在前端提供手动输入 IP 连接兜底入口。
