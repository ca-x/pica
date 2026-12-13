# Pica

[English](README.md) · **简体中文** · [下载最新版](https://github.com/ca-x/pica/releases/latest)

用 Pica 为 Codex、Claude Code、Gemini CLI 等 Agent 选择模型，预览并保存配置。你可以连接远程 Magpie，也可以直接使用自己的 API 密钥。

Agent 直接连接你选择的服务。退出 Pica 后，已配置的模型仍然可用，不需要本地代理。

## 安装

### Arch Linux

AUR 提供两个独立的包，按需安装。以下命令使用 `yay`，也可以换成 `paru`。

| 版本 | 安装命令 |
| --- | --- |
| [桌面版](https://aur.archlinux.org/packages/pica-desktop-bin) | `yay -S pica-desktop-bin` |
| [终端版](https://aur.archlinux.org/packages/pica-bin) | `yay -S pica-bin` |

安装后，在应用菜单中打开 Pica，或在终端运行 `pica`。通过 AUR 安装的版本随 `yay -Syu` 或 `paru -Syu` 更新。

### Windows、macOS 和 Linux

打开[下载页](https://github.com/ca-x/pica/releases/latest)，在 Assets 中选择对应的压缩包。

| 系统 | 桌面版 | 终端版 |
| --- | --- | --- |
| Windows x86_64 | `pica-desktop-windows-x86_64.tar.gz` | `pica-windows-x86_64.tar.gz` |
| macOS Apple 芯片 | `pica-desktop-macos-aarch64.tar.gz` | `pica-macos-aarch64.tar.gz` |
| Linux x86_64 | `pica-desktop-linux-x86_64.tar.gz` | `pica-linux-x86_64.tar.gz` |

解压后打开 `pica-desktop`。如果下载的是终端版，在解压目录运行 `./pica`。Windows 用户在 PowerShell 中运行 `.\pica.exe`。

## 配置第一个模型

首次打开桌面版，在「已保存来源」中选择一种方式：

* **连接 Magpie**：填写服务器的 HTTPS 地址和密钥，点击「连接并同步」。如果只需要模型，可以关闭 MCP、技能和提示词同步。
* **添加提供商**：选择厂商模板或自定义接口，填写 API 地址和密钥。模型 ID 留空时，Pica 会尝试获取模型列表。如果提供商不支持查询，请手动填写模型 ID。

![在模型页按来源、提供商和关键词筛选模型](docs/screenshots/models.zh-CN.png)

1. 在「模型」中搜索模型名、别名或提供商。模型较多时，先限定来源，再输入关键词。常用模型可以收藏。
2. 点击模型旁的「配置 Agent」，选择目标 Agent。使用 Codex 时，请选择支持 Responses 的接口，仅支持 Chat Completions 的接口不适用。
3. 点击「预览配置」，核对模型和地址，再点「校验并保存」。使用 VS Code、JetBrains Copilot、WorkBuddy 或 ZCode 时，还需要在对应应用中选中新增的模型。

| 为 Claude Code 选择模型 | 添加自定义提供商 |
| --- | --- |
| ![Claude Code 的配置页](docs/screenshots/agent.zh-CN.png) | ![深色模式下的提供商表单](docs/screenshots/provider.zh-CN.png) |

## 管理配置和同步

* **修改或恢复配置**：在「Agent 配置」中选择 Agent，打开要编辑的文件。要撤销上次写入，点击「预览上次备份」，确认后保存。自动写入 YAML 可能丢失注释，需要保留注释时请手动编辑。Qwen 自动写入适用于 1.x。
* **分配资源**：在「技能」「MCP」或「提示词」中选择目标 Agent 和资源。Pica 不会上传本地技能，也不会覆盖同名技能。移除 MCP 时会保留手动修改过的条目。提示词会追加到全局指令文件。只分配你信任的资源。
* **后台同步**：桌面版启动时同步 Magpie，之后每五分钟同步一次。首次关闭窗口时，可以选择退出或最小化到托盘继续同步。要更改选择，打开「设置」中的「关闭窗口时」。
* **移除来源**：在「已保存来源」中移除来源不会删除 Agent 配置，也不会使密钥失效。要停用密钥，请到签发密钥的服务中撤销。

## 在终端中使用

直接运行 `pica` 打开交互菜单。也可以用命令连接 Magpie。把示例地址换成你的服务器地址，按提示输入密钥。`remote` 是你给这个来源起的名字。

```sh
pica add remote https://magpie.example.org
pica sync
pica search 'deepseek flash' --source remote --limit 20
```

| 想做什么 | 命令 |
| --- | --- |
| 查看支持的提供商和 Agent | `pica providers`、`pica agents` |
| 查看已保存来源和资源 | `pica sources`、`pica list` |
| 查看 Codex 当前配置 | `pica status codex` |
| 查看全部命令 | `pica --help` |

`pica apply 来源 Agent 类型 资源ID` 会直接写入配置，不显示桌面版的预览。类型可以是 `model`、`skill`、`mcp`、`remove-mcp` 或 `prompt`。

## 保护密钥

请写完整的 `https://` 地址，省略协议时 Pica 默认使用 HTTP。终端输入密钥时不会回显，也可以通过 `PICA_KEY` 提供密钥。

**不要分享 `~/.pica/state.json`、Agent 配置文件、`.pica.bak` 备份或含密钥的预览截图。** 这些内容可能包含明文密钥。
