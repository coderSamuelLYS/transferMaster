# transferMaster

<img src="src-tauri/icons/128x128.png" width="128" height="128" alt="transferMaster" align="right" />

transferMaster 是一款面向 Windows 10/11 的开源局域网数据迁移工具。两台电脑连在同一局域网，即可把文件从旧电脑迁到新电脑，不需要网盘、U 盘，也不经过公网服务器。

[![CI](https://github.com/coderSamuelLYS/transferMaster/actions/workflows/build-windows.yml/badge.svg)](https://github.com/coderSamuelLYS/transferMaster/actions/workflows/build-windows.yml)
[![Windows](https://img.shields.io/badge/Windows-.exe%20%2F%20.msi-blue?logo=windows)](https://github.com/coderSamuelLYS/transferMaster/releases)

<p align="center">
  <img src="docs/screenshots/role-select.png" alt="选择本机角色" width="720" />
  <img src="docs/screenshots/transfer-monitor.png" alt="传输进度" width="720" />
</p>

- **速度**：底层使用 Windows 原生 SMB 3 和 Robocopy 多线程拷贝
- **少配置**：同一网段下自动发现设备，也可以手动输入 IP
- **过程可见**：向导式流程，传输时显示速率和进度
- **传完即清**：自动拆除临时账号、共享和防火墙规则，崩溃后再打开也会继续清理

## 系统要求

真实迁移需要两台 Windows 10 或 Windows 11（x86_64）电脑，位于同一局域网，发送端需要管理员权限。

macOS 和 Linux 可以用于开发联调：界面和配对可用，文件传输为模拟实现。

## 获取应用

Windows 安装包（`.exe` / `.msi`）由 GitHub Actions 构建，发布在 [Releases](https://github.com/coderSamuelLYS/transferMaster/releases)。

若还没有正式版本，可在 [Actions](https://github.com/coderSamuelLYS/transferMaster/actions) 下载最近一次成功的构建产物，或按下方说明从源码编译。

## 使用方法

1. 在旧电脑和新电脑上安装并打开 transferMaster。
2. 旧电脑选择发送端，新电脑选择接收端。
3. 在新电脑上选择发现到的旧电脑；若未出现，可手动输入 IP。
4. 输入旧电脑显示的 6 位配对码。
5. 在旧电脑上勾选要迁移的文件夹，确认新电脑磁盘空间足够后开始传输。

## 工作原理

发送端会创建一次性本地账号（`TM_Tmp_XXXX`）和只读 SMB 共享，并添加仅允许接收端 IP 访问 TCP 445 的临时防火墙规则。接收端挂载共享后，使用 Robocopy（`/MT:16`）拉取文件。

配对码通过 HMAC-SHA256 校验，连续失败 5 次后作废。SMB 凭据使用 AES-256-GCM 加密传输。临时资源会先记录到 `%LOCALAPPDATA%\transferMaster\state.json`，因此正常结束、取消、关闭窗口，或崩溃后再次启动，都可以按记录完成清理。

请在可信的局域网中使用，不要将配对码发给不打算接收文件的设备。

## 故障排查

| 情况 | 说明 |
| --- | --- |
| 发现不了对方设备 | 确认两台电脑在同一网段，并关闭路由器的 AP 隔离；仍不行时手动输入 IP。 |
| 发送端无法准备共享 | 发送端需要以管理员权限运行。 |
| 在 macOS / Linux 上无法真正传文件 | 真实传输仅支持 Windows。其他平台使用 Mock，只用于开发联调。 |

## 从源码构建

需要 Node.js 22、[pnpm](https://pnpm.io/) 和 Rust stable。Windows 安装包请在 Windows 上构建，或使用本仓库的 GitHub Actions。Tauri 的系统依赖见 [官方文档](https://v2.tauri.app/start/prerequisites/)。

```bash
pnpm install
pnpm tauri dev      # 开发
pnpm tauri build    # 打包
```

若在 macOS 上使用 Homebrew 安装的 rustup，需要先加入 `PATH`：

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
```

在非 Windows 系统上，`pnpm tauri dev` 会使用 Mock 引擎。若要在同一台机器上同时运行发送端和接收端（真实 UDP 发现与控制面）：

```bash
TRANSFER_MASTER_PORT=48557 cargo run --manifest-path src-tauri/Cargo.toml
```

```bash
pnpm build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

推送到 `main`、向 `main` 提交 Pull Request，或打上 `v*` 标签时，[build-windows.yml](.github/workflows/build-windows.yml) 会在 `windows-latest` 上运行测试并生成安装包。

## 许可证

暂未添加开源许可证。
