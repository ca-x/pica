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

打开「提供商」→「添加提供商」，选择 Magpie、厂商模板或自定义接口。填写 HTTPS 地址和密钥。自定义接口可选 OpenAI Responses、Chat Completions、Anthropic Messages 或 Google Gemini。模型 ID 留空时自动拉取列表；接口不提供列表时，可以手动填写。

只需要模型时，直接点「保存提供商」。要同步资源，先点「检测同步能力」。Pica 只显示当前地址和密钥能读取的选项：勾选「同步 MCP 服务器」或「同步技能和提示词」再保存。自定义提供商只要兼容 Magpie 的资源接口，也可以使用这两项。

![在模型页按来源、提供商和关键词筛选模型](docs/screenshots/models.zh-CN.png)

1. 在「模型」中搜索模型名、别名或提供商。模型较多时，先限定来源，再输入关键词。常用模型可以收藏。
2. 点击模型旁的「配置 Agent」，选择目标 Agent。Codex 需要 Responses 接口。要验证模型能否回复，点击「测试」并确认协议。这会发送一次简短请求，可能产生费用。
3. 点击「预览配置」，核对模型和地址，再点「校验并保存」。使用 VS Code、JetBrains Copilot、WorkBuddy 或 ZCode 时，还需要在对应应用中选中新增的模型。

| 为 Claude Code 选择模型 | 添加自定义提供商 |
| --- | --- |
| ![Claude Code 的配置页](docs/screenshots/agent.zh-CN.png) | ![深色模式下的提供商表单](docs/screenshots/provider.zh-CN.png) |

## 管理配置和同步

* **修改或恢复配置**：在「Agent 配置」中选择 Agent，打开要编辑的文件。要撤销上次写入，点击「预览上次备份」，确认后保存。自动写入 YAML 可能丢失注释，需要保留注释时请手动编辑。Qwen 自动写入适用于 1.x。
* **分配资源**：在「技能」「MCP」或「提示词」中选择目标 Agent 和资源。Pica 不会上传本地技能，也不会覆盖同名技能。移除 MCP 时会保留手动修改过的条目。提示词会追加到全局指令文件。只分配你信任的资源。
* **更新技能**：同步只更新资源库。要替换 Agent 已安装的技能，在「技能」中点「更新技能」。更新或移除前会备份到 `~/.pica/skill-backups`。同名本地技能或手动改过的副本不会被替换。共用技能目录的 Agent 会看到相同的更改。
* **后台同步**：桌面版在启动时和运行期间每五分钟同步已启用的提供商。首次关闭窗口时，可以选择退出或最小化到托盘继续同步。要更改选择，打开「设置」中的「关闭窗口时」。
* **移除提供商**：移除提供商不会删除 Agent 配置，也不会使密钥失效。要停用密钥，请到签发密钥的服务中撤销。

## 在终端中使用

直接运行 `pica` 打开交互菜单。也可以用命令连接 Magpie。把示例地址换成你的服务器地址，按提示输入密钥。`remote` 是你给这个来源起的名字。

```sh
pica add remote https://magpie.example.org
pica probe remote
pica sync
pica search 'deepseek flash' --source remote --limit 20
```

| 想做什么 | 命令 |
| --- | --- |
| 查看支持的提供商和 Agent | `pica providers`、`pica agents` |
| 查看已保存来源和资源 | `pica sources`、`pica list` |
| 查看 Codex 当前配置 | `pica status codex` |
| 探测自定义提供商并启用两项资源同步 | `pica probe custom --mcp --library` |
| 发送一次可能计费的推理请求 | `pica test remote MODEL_ID --protocol gemini` |
| 调整 Codex 推理强度 | `pica set codex effort high` |
| 查看手动接入信息，不显示密钥 | `pica connection remote AGENT MODEL_ID` |
| 查看全部命令 | `pica --help` |

`pica apply 来源 Agent 类型 资源ID` 会直接写入配置，不显示桌面版的预览。类型可以是 `model`、`skill`、`update-skill`、`remove-skill`、`mcp`、`remove-mcp` 或 `prompt`。需要在应用内设置的客户端，请使用「连接信息」；Zoo Code 和 Infinitary 需要导入生成的文件。

## 保护密钥

请写完整的 `https://` 地址，省略协议时 Pica 默认使用 HTTP。终端输入密钥时不会回显，也可以通过 `PICA_KEY` 提供密钥。

**不要分享 `~/.pica/state.json`、Agent 配置文件、`.pica.bak` 备份或含密钥的预览截图。** 这些内容可能包含明文密钥。
