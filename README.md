# transferMaster — Windows 局域网极速迁移工具

`transferMaster` 是一款面向 Windows 10/11 换机场景的现代开源局域网数据迁移工具（基于 **Tauri v2 + Rust + React + Tailwind CSS**），结合苹果迁移助理般的极简向导体验与 Windows 原生 **SMB 3.x + Robocopy 16 线程**吞吐性能，并内置 macOS Mock 联调层与全自动清理自愈机制。

GitHub 仓库：[coderSamuelLYS/transferMaster](https://github.com/coderSamuelLYS/transferMaster)

## 核心特性

* **极简 5 步线性向导**：角色选择 → 6 位配对码握手 → 目录与磁盘空间校验 → 实时速率遥测 → 完成与自动清理。
* **零配置局域网发现**：UDP `48555` 多网卡广播自动发现同网段设备，并支持手动输入 IP 兜底连接。
* **加密握手与凭据保护**：
  * 6 位随机配对码通过 `HMAC-SHA256` 校验（5 次错误自动作废）。
  * 临时 SMB 账号密码通过 `AES-256-GCM` 加密传输，不以明文暴露给前端或网络。
* **Windows 原生极速传输与 NTFS ACL 闭环**：
  * 发送端自动创建一次性受限本地账号 `TM_Tmp_XXXX`，授予目标目录只读 **NTFS ACL (`icacls`)** 与 **SMB 只读共享 (`New-SmbShare`)**，并添加仅限接收端 IP、TCP 445 的临时防火墙规则。
  * 接收端静默挂载 `IPC$` 并拉起 `robocopy.exe /E /MT:16 /BYTES /NC /NDL /XJ`，内置 **GBK (CP936) / UTF-8 / UTF-16LE** 多编码解析与单文件失败重试。
* **安全无残留与崩溃自愈**：
  * 创建资源前先落盘 `%LOCALAPPDATA%\transferMaster\state.json`；结束、取消、窗口关闭或异常崩溃重启后自动按序销毁共享、ACL、防火墙规则与临时本地账号。

## macOS 本地开发与联调

> 如果本机 Rust 通过 Homebrew `rustup` 安装，请将 `/opt/homebrew/opt/rustup/bin` 加入 `PATH`：

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"

# 安装依赖
pnpm install

# 启动 Tauri 桌面端联调（macOS 自动运行 Mock 模拟引擎）
pnpm tauri dev
```

### 同机双实例联调（真实 UDP 发现 + Axum 控制面）

```bash
# 终端 1（发送端）
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
pnpm tauri dev

# 终端 2（接收端）
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
TRANSFER_MASTER_PORT=48557 cargo run --manifest-path src-tauri/Cargo.toml
```

## 测试与 Windows 打包

```bash
# 前端 TypeScript 检查与构建
pnpm build

# Rust 单元测试与 Axum 控制面集成测试
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

推送到 GitHub `main` 分支或打 `v*` 标签后，[build-windows.yml](.github/workflows/build-windows.yml) 会自动在 `windows-latest` 上运行全量测试并产出 Windows `.exe` (NSIS) 与 `.msi` 安装包。
