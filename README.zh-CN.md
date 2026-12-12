# Pica

[English](README.md) · **简体中文** · [下载](https://github.com/ca-x/pica/releases/latest)

Rust 编写的远程 Magpie 客户端和 Agent 配置工具。写入目标 Agent 的是远程地址和凭据，不需要本地代理。退出 Pica 后已写入的配置仍然可用。

![模型与提供商：按来源、厂商和关键词筛选模型](docs/screenshots/models.zh-CN.png)

| 为 Claude Code 选择模型，预览配置 | 深色模式下添加自定义提供商 |
| --- | --- |
| ![Agent 配置](docs/screenshots/agent.zh-CN.png) | ![添加提供商](docs/screenshots/provider.zh-CN.png) |

以上为 Linux 桌面版实拍，使用示例来源。点击截图可查看大图。

首次使用时，在**已保存来源**里连接 Magpie 或添加提供商。点击 Pica 旁的按钮可收起侧栏，悬停在图标上查看名称。收起和展开都保留当前页面和筛选条件。

## 运行

使用稳定版 Rust。Linux 桌面构建需要 GTK 4 开发包和 pkg-config。纯终端使用不需要 GTK。

```sh
cargo run --locked -- --help
cargo run --locked --manifest-path desktop/Cargo.toml
```

桌面端使用 NSH 0.9.0。连接 Magpie 时可单独关闭 MCP 或技能与提示词同步。程序启动时和运行期间每五分钟同步一次。首次关闭窗口时，选择退出或最小化到托盘继续同步。可在**设置 → 关闭窗口时**更改选择。设置页还可切换语言、主题、登录启动和检查更新。

在「添加提供商」选择模板或自定义接口。模型 ID 留空会尝试拉取模型列表。「已保存来源」可以单独刷新和移除来源；移除不会吊销密钥，也不会删除 Agent 文件。在「模型」中收藏常用模型，点「配置 Agent」带入来源和型号。Chat Completions 与 Responses 是不同接口，不会把仅支持 Chat 的模板交给 Codex。

在「Agent 配置」选择目标、来源和模型，预览写入内容后保存。Codex 和 Claude Code 的选项先应用到草稿。Gemini CLI、Pi、Copilot 等涉及多个配置文件，保存前检查全部草稿和外部改动。手动编辑器也可打开上一次备份。WorkBuddy、JetBrains Copilot、VS Code、ZCode 等写入可选模型，仍需在目标应用中选择。Qwen 自动写入面向 1.x。YAML 自动写入会重新序列化，若需保留注释请使用手动编辑。

## 终端

```sh
cargo install --path . --locked
pica add remote https://magpie.example.org
pica sync
pica search 'deepseek flash' --source remote --limit 20
pica providers
pica sources
pica refresh remote
pica search --favorites
pica agents
pica status codex
pica edit codex 0
pica set codex effort high
pica set claude subagent vendor/model
pica restore codex 0
pica copy-skill codex claude my-skill
```

新增来源不会覆盖同名记录。桌面端在「已保存来源 → 编辑来源」修改配置；终端使用 `pica add 名称 地址 --kind 插件 --replace` 重新提交完整配置。只有插件和地址与已保存记录相同时，密钥才可留空沿用。自定义 API 可加 `--fetch-icon` 获取站点图标。

`pica` 无参数打开交互菜单。`pica apply 来源 Agent 类型 资源ID` 直接写入，类型为 `model`、`mcp`、`remove-mcp`、`prompt` 或 `skill`。`pica list` 查看资源。提示词追加到目标的全局指令文件。移除 MCP 时核对配置，手改过的条目保留。分配技能时同名本地目录不会被替换，本地技能也不会上传。仅分配你信任的资源。

密钥通过隐藏输入或 `PICA_KEY` 提供。请使用 HTTPS；未写协议时使用 HTTP。`~/.pica/state.json`、Agent 配置和 `.pica.bak` 备份可能含明文密钥，请勿分享。偏好保存在 `~/.pica/preferences.json`。NSH 原生翻译文件位于 `desktop/locales`。终端帮助和菜单默认跟随桌面语言，使用 `PICA_LANG=en` 或 `PICA_LANG=zh-CN` 覆盖。部分后端提示目前为中文。

## 验证

```sh
cargo test --locked
cargo test --locked --manifest-path desktop/Cargo.toml
```

桌面测试使用 NSH Headless，不写入真实用户配置。手动运行 GitHub Actions 的 `Build and release` 可预检三个平台的二进制、NSH 安装包、`latest.json` 与校验和，只上传构建产物，不发布。推送与两个 Cargo 包和 `desktop/nsh.json` 版本一致的 `vX.Y.Z` 标签才会创建 GitHub Release。稳定版发布后，AUR 工作流会校验 Linux 安装包，再发布 `pica-bin` 和 `pica-desktop-bin`。通过 AUR 安装的版本请使用包管理器升级。
