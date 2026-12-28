# Pica

[English](README.md) · **简体中文** · [下载各版本](https://github.com/ca-x/pica/releases)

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

打开[桌面版发布页](https://github.com/ca-x/pica/releases?q=desktop-v)或[CLI 发布页](https://github.com/ca-x/pica/releases?q=cli-v)，在 Assets 中选择对应的压缩包。

| 系统 | 桌面版 | 终端版 |
| --- | --- | --- |
| Windows x86_64 | `pica-desktop-windows-x86_64.tar.gz` | `pica-windows-x86_64.tar.gz` |
| macOS Apple 芯片 | `pica-desktop-macos-aarch64.tar.gz` | `pica-macos-aarch64.tar.gz` |
| Linux x86_64 | `pica-desktop-linux-x86_64.tar.gz` | `pica-linux-x86_64.tar.gz` |

解压后打开 `pica-desktop`。如果下载的是终端版，在解压目录运行 `./pica`。Windows 用户在 PowerShell 中运行 `.\pica.exe`。

### 从源码构建桌面版

构建时需要 Rust、NSH 0.11.1 和相应平台的开发库。独立程序内嵌 TSX 编译产物，运行时不需要 Node.js、NSH CLI 或单独的 JS 文件。Linux 仍需 GTK 4 等系统库。

```sh
cd desktop
nsh check
nsh build --release
cargo test --release --locked --features standalone
cargo build --release --locked --features standalone
```

## 更新 Pica

桌面版 (`desktop-vX.Y.Z` → `pica-desktop-bin`) 与终端版 (`cli-vX.Y.Z` → `pica-bin`) 独立发布，分别检查各自的稳定版本。**从 v0.2.23 及更早的合并版迁移时，请手动下载对应客户端一次，或通过 AUR 更新。**

独立桌面版和交互式终端默认启动时检查更新，安装前询问。打开「关于 → 自动更新」可关闭检查，或开启后台自动下载、安装并重启。完整应用包由 NSH 更新。独立程序下载对应平台的发布包，校验 SHA-256 后替换。包管理器安装的版本请通过原渠道更新。

桌面版与终端共用更新设置。代理支持 HTTP、HTTPS、SOCKS5 和 SOCKS5H，留空使用系统设置。已登录 GitHub CLI 时，Pica 自动使用 `gh` 的 github.com 令牌查询 GitHub API，不保存令牌，也不发送给附件下载地址。

```sh
pica update --check                         # 只检查
pica update                                 # 更新终端版
pica update --proxy http://127.0.0.1:7890   # 保存更新代理
pica update --proxy ""                      # 恢复默认代理
pica update --auto install                  # 启动时自动检查并安装
pica update --auto on                       # 启动时检查，安装前询问
pica update --auto off                      # 关闭启动检查
```

## 配置第一个模型

打开「提供商」→「添加提供商」，选择 Magpie、厂商模板或自定义接口。填写 HTTPS 地址和密钥。自定义接口可选 OpenAI Responses、Chat Completions、Anthropic Messages 或 Google Gemini。模型 ID 留空时自动拉取列表；接口不提供列表时，可以手动填写。

点击「保存提供商」后，Pica 立即保存配置，在后台获取网站图标和模型列表。新提供商默认勾选「自动同步可用的 MCP、技能和提示词」。兼容 Magpie 资源接口的提供商会按实际支持的项目同步。只需要模型时，取消勾选即可。

| 连接提供商，选择同步内容 | 搜索模型，收藏常用项 |
| --- | --- |
| ![Magpie 的同步选项](docs/screenshots/provider.zh-CN.png) | ![模型列表](docs/screenshots/models.zh-CN.png) |

1. 在「模型」中搜索模型名、别名或提供商。模型较多时，先限定来源，再输入关键词。常用模型可以收藏。
2. 点击模型旁的「配置 Agent」，选择目标 Agent。Codex 需要 Responses 接口。要验证模型能否回复，点击「测试」并确认协议。这会发送一次简短请求，可能产生费用。
3. 核对 Agent、来源和模型后点「切换」。Pica 会备份已有配置并写入新模型。对于 Codex、OpenCode、Pi 等支持本地模型目录的客户端，Pica 会同步当前来源的模型列表，并将所选模型设为默认值。VS Code、JetBrains Copilot、WorkBuddy 和 ZCode 还需在应用内选中新增的模型。
4. 「Agent 配置」默认按来源分组。在来源旁选择模型，点「配置」可同时修改主模型和该 Agent 支持的推理、角色或权限选项。当前模型卡片会显示「思考等级」，选择后立即保存并备份；更多参数可点「模型设置」。点「编辑当前配置」修改已识别的来源和模型。搜索模型或关闭「按来源分组」可查看逐条结果。
5. 只显示「连接信息」的客户端需手动填写模型 ID、对应协议的接口地址和密钥。显示「生成导入文件」的客户端还需导入文件。要检查配置原文，请打开「高级配置」，点模型旁的「预览配置」。

**Codex 列表没更新？** 升级后先在当前模型旁点「配置」→「保存并切换」，让 `model_catalog_json` 指向完整的 `~/.codex/pica-model-catalog.json`。已有的自定义目录不会被覆盖。

- 共享后台可能仍持有启动时的列表，重开普通终端不一定生效。运行 `codex --no-daemon`，输入 `/model`（不是 `/models`）即可独立查看，不影响其他任务。
- 检测到列表可能过期时，桌面端可点「重启 Codex 后台」，TUI 可在 Agent → Codex 中选择该项，阅读提示后按大写 `R` 确认。Pica 不会自动重启。`codex app-server daemon restart` 只重启对应 `CODEX_HOME` 的共享后台，不是结束所有 Codex 进程，但连接它的会话可能断开，运行中或排队的任务可能中断。请等任务结束再操作，然后重新打开 Codex。使用独立后台的 IDE 需单独重启。

| 为 Codex 选择模型 | 保存前核对配置，图中密钥为示例 |
| --- | --- |
| ![选择 GPT-5.4](docs/screenshots/agent.zh-CN.png) | ![Codex 配置预览](docs/screenshots/preview.zh-CN.png) |

**其他客户端的模型设置**

- **Pi**：开启思考时，Pica 会同步所选模型在 `models.json` 中的 `reasoning`，并按需补充 `xhigh` 或 `max` 的 `thinkingLevelMap`。实际支持的等级由模型和接口决定。若本地配置显式禁用了该能力或等级，Pica 会提示检查，不会覆盖。
- **OpenCode**：若 `enabled_providers` 或 `disabled_providers` 排除了 `pica`，请先检查提供商限制。已有 `opencode.jsonc` 时请手动编辑，避免丢失注释。

## 选择桌面端的 Agent 和功能

打开「设置 → 应用与功能」。升级后默认启用全部 Agent 和功能。

- **选择 Agent**：可仅保留当前 Agent，也可搜索名称或 ID 逐个开关。至少保留一个。桌面端不会再读写已停用 Agent 的配置、向它分配资源或自动更新它的技能。共用技能目录的 Agent 仍能看到同一份文件。
- **仅切换提供商**：在「切换提供商」页选好 Agent 和模型，点击「切换」。要添加或编辑连接，点「管理提供商」。需要手动配置或导入的 Agent 仍会显示连接信息或生成导入文件。
- **启用全部功能**：恢复完整界面，保留已选 Agent。也可以单独开关模型浏览与测试、高级编辑、技能、MCP 和提示词。关闭功能不会删除已有配置，也不影响提供商资源库的刷新。

## 查找和分配技能

在「技能」顶部输入关键词搜索 skills.sh，或粘贴 `owner/repo`、公开的 GitHub 或 GitLab 仓库地址。点「加入资源库」下载技能。加入资源库不会写入 Agent，分配前请核对来源和文件内容。

![在线查找 Rust 技能](docs/screenshots/find.zh-CN.png)

1. 点「选择」，勾选技能、整个来源或全部筛选结果。点「按 Agent」，勾选目标，点「启用」并确认。
2. 点击技能名可展开说明。下方亮显并打勾的 Agent 已启用，淡显的未启用，点击图标可单独切换。「全部」针对本机检测到配置目录的 Agent，共用技能目录只写一次。关闭只移除 Pica 管理且未修改的副本。
3. 在「设置 → 技能安装方式」勾选「软链接」后，新安装和更新改用软链接，默认仍为复制。软链接让相同版本共享文件，编辑会影响其他链接。Windows 桌面版启动时会请求管理员权限，无需开启开发者模式即可创建软链接；仍无法创建时会改为复制。

| 批量选择技能和 Agent | 查看分配状态，更新技能 |
| --- | --- |
| ![勾选多个 Agent](docs/screenshots/batch.zh-CN.png) | ![技能和已分配的 Agent 图标](docs/screenshots/skills.zh-CN.png) |

## 管理配置和同步

* **界面风格**：在「设置 → 界面与语言 → 界面风格」选择默认的 Pica 或 [Omarchy](https://github.com/native-shell/nsh-omarchy)。「跟随 Omarchy」会实时读取本机配色，启动时未找到可用配色则使用 Tokyo Night。未安装 Omarchy 也能选「浅色」（Flexoki Light）或「深色」（Tokyo Night）。
* **修改或恢复配置**：在「Agent 配置」中选择 Agent，点「高级配置」打开文件。要撤销上次写入，点击「预览上次备份」，确认后保存。自动写入 YAML 可能丢失注释，需要保留注释时请手动编辑。Qwen 自动写入适用于 1.x。
* **分配资源**：在「技能」「MCP」或「提示词」中选择目标 Agent 和资源。Pica 不会上传本地技能，也默认保留同名技能。移除 MCP 时会保留手动修改过的条目。提示词会追加到全局指令文件。只分配你信任的资源。
* **管理单个 Agent 的技能**：在「Agent 配置」中选择 Agent，点击「已安装技能」查看实际安装数量和技能目录。可按名称或来源搜索，在「可安装」中为当前 Agent 添加技能。点击「选择」可勾选多个技能，批量移除分配或备份并移除本地技能。
* **更新技能**：同步只更新资源库。在「技能」中点技能名称旁的「更新技能」，核对 Agent 列表后，一次更新该技能所有待更新的受管副本。也可以在设置中开启「自动更新已安装技能」，让完整同步自动更新 Pica 托管且未被修改的副本（终端技能页按 `u` 切换）。更新或移除前会备份到 `~/.pica/skill-backups`。批量操作与自动更新跳过本地同名技能和手动改过的副本。点带锁的 Agent 图标，可接管并保留本地内容、替换为来源版本，或将本地技能移到备份目录。共用技能目录的 Agent 会看到相同的更改。
* **自动同步**：桌面版默认在启动时和每 5 分钟刷新 Magpie 和自定义提供商的自动发现模型及已启用资源，不替换手填模型。可在「设置 → 自动同步」勾选「启用自动同步」，选择 1、5、15、30、60 分钟，或取消勾选后使用「立即同步」。在「启动与窗口」可查看开机启动状态，或选择关闭窗口后最小化到托盘继续同步。
* **移除提供商**：移除提供商不会删除 Agent 配置，也不会使密钥失效。要停用密钥，请到签发密钥的服务中撤销。

* **关于 Pica**：打开侧栏「关于」，查看当前版本、检查更新、阅读更新日志或反馈问题。

## 在终端中使用

直接运行 `pica` 打开键盘界面。按 `l` 切换中英文，设置自动保存并与桌面端共用。启动时优先使用 `PICA_LANG`。`1` 至 `6` 或 `Tab` 切换页面，`↑` `↓` 或 `j` `k` 移动，`/` 搜索。搜索时按方向键进入结果列表，`Enter` 选择，`Esc` 清空筛选。按 `?` 查看快捷键，长弹窗可用 `↑` `↓` 滚动，`Esc` 返回，`q` 退出。

按 `/` 输入多个关键词。搜索时 `Ctrl+U` 清空，`Ctrl+W` 删除上一词，`Ctrl+N/P` 移动光标。按 Enter 保留筛选。

- 在模型、技能和 Agent 页按 `Space` 单选或取消，`A` 全选筛选结果，`I` 反选筛选结果。筛选外的选择会保留。模型页按 `f` 批量收藏，若已全部收藏则取消收藏。
- 在模型或技能页按 `@`，搜索目标 Agent，按 Enter 预览并按 `y` 确认。应用当前光标所在的模型或单目标模式中待新增的技能。没有待新增项时应用当前技能，存在待移除项时需先处理这些改动。按 Esc 返回原来的搜索位置。

![终端模型列表与快捷键](docs/screenshots/tui.zh-CN.png)

按 `n` 在终端内添加提供商，输入编号或搜索名称，按 Enter 选择。按 `s` 同步，`f` 收藏模型。Agent 页 `2` 按配置文件和目录显示检测状态，按 `i` 查看路径，`e` 编辑配置。按 Enter 打开单个 Agent 的设置，可切换到该 Agent 兼容的模型，或修改思考等级；模型切换在预览确认后写入，思考等级选择后立即保存并备份。Agent 页按 `t` 也可直接打开思考等级选择；模型配置预览会显示当前思考等级。

### 在终端分配技能

- **单个 Agent**。按 `4` 打开技能页，按 `a` 选择目标。用 `/` 搜索 `pi`，按 Enter 选中。顶部显示实际安装数，`[x]` 表示勾选。用空格调整，`+` 待新增，`-` 待移除，`x` 撤销当前目标的改动。各 Agent 的待应用改动在本次会话中分别保留。
- **应用前核对**。按 `b` 查看新增、移除和目标目录，按 `y` 应用或 `n` 返回继续调整。只移除 Pica 管理且未修改的副本，先备份再移除。手动安装或修改过的技能会保留。
- **多个 Agent**。在技能页按 `m`，先勾选技能，按 `b` 切换到目标列表，勾选多个 Agent，再按 `b` 预览、`y` 应用。两步都支持搜索、空格、`A` 全选和 `I` 反选筛选结果。只补装缺少的技能，保留已有副本。本地技能按预览中列出的来源复制。共用目录只写一次。按 `m` 退出多目标模式。

也可以用命令连接 Magpie。把示例地址换成你的服务器地址，按提示输入密钥。`remote` 是你给这个来源起的名字。

```sh
pica add remote https://magpie.example.org
pica probe remote
pica sync
pica search 'deepseek flash' --source remote --limit 20
pica find-skills rust
pica install-skill apollographql/skills rust-best-practices
```

| 想做什么 | 命令 |
| --- | --- |
| 查看支持的提供商和 Agent | `pica providers`、`pica agents` |
| 查看已保存来源和资源 | `pica sources`、`pica list` |
| 查看 Codex 当前配置 | `pica status codex` |
| 探测自定义提供商并启用两项资源同步 | `pica probe custom --mcp --library` |
| 发送一次可能计费的推理请求 | `pica test remote MODEL_ID --protocol gemini` |
| 调整 Codex 思考等级 | `pica set codex effort high` |
| 查看手动接入信息，不显示密钥 | `pica connection remote AGENT MODEL_ID` |
| 查看全部命令 | `pica --help` |

`pica apply 来源 Agent 类型 资源ID` 会直接写入配置，不显示桌面版的预览。类型可以是 `model`、`skill`、`update-skill`、`remove-skill`、`mcp`、`remove-mcp` 或 `prompt`。需要在应用内设置的客户端，请使用「连接信息」；Zoo Code 和 Infinitary 需要导入生成的文件。

## 保护密钥

请写完整的 `https://` 地址，省略协议时 Pica 默认使用 HTTP。终端输入密钥时不会回显，也可以通过 `PICA_KEY` 提供密钥。

**不要分享 `~/.pica/state.json`、Agent 配置文件、`.pica.bak` 备份或含密钥的预览截图。** 这些内容可能包含明文密钥。
