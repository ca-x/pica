# Pica

**English** · [简体中文](README.zh-CN.md) · [Download the latest release](https://github.com/ca-x/pica/releases/latest)

Use Pica to choose a model for Codex, Claude Code, Gemini CLI or another agent. Preview the configuration before you save it. Connect to a remote Magpie server or use your own API key.

Your agent connects directly to the service you choose. You can quit Pica and keep using the model without a local proxy.

## Install Pica

### Arch Linux

The desktop app and the CLI are available separately on the AUR. Install either or both. You can substitute `paru` for `yay`.

| Version | Install command |
| --- | --- |
| [Desktop app](https://aur.archlinux.org/packages/pica-desktop-bin) | `yay -S pica-desktop-bin` |
| [CLI](https://aur.archlinux.org/packages/pica-bin) | `yay -S pica-bin` |

Open Pica from your application menu or run `pica` in a terminal. Update AUR installations with `yay -Syu` or `paru -Syu`.

### Windows, macOS and Linux

Open the [latest release](https://github.com/ca-x/pica/releases/latest). Under Assets, download the archive for your system.

| System | Desktop app | CLI |
| --- | --- | --- |
| Windows x86_64 | `pica-desktop-windows-x86_64.tar.gz` | `pica-windows-x86_64.tar.gz` |
| macOS on Apple silicon | `pica-desktop-macos-aarch64.tar.gz` | `pica-macos-aarch64.tar.gz` |
| Linux x86_64 | `pica-desktop-linux-x86_64.tar.gz` | `pica-linux-x86_64.tar.gz` |

Extract the archive and open `pica-desktop`. For the CLI, run `./pica` in the extracted folder. On Windows, run `.\pica.exe` in PowerShell.

## Set up your first model

When you first open the desktop app, choose one of these options in **Saved sources**:

* **Connect Magpie**. Enter your server's HTTPS address and key, then select **Connect and sync**. If you only need models, clear **Sync MCP servers** and **Sync skills and prompts**.
* **Add provider**. Choose a preset or a custom endpoint. Enter the API address and key. Leave the model ID blank to fetch the model list. If your provider doesn't offer a list, enter the model ID yourself.

![Filter models by source, provider and keyword](docs/screenshots/models.en.png)

1. In **Models**, search by model name, alias or provider. For a large catalog, pick a source first. Mark frequent choices as favorites.
2. Select **Configure agent** next to the model and choose your agent. Codex needs a Responses endpoint. An endpoint that only supports Chat Completions won't work.
3. Select **Preview**, check the model and endpoint, then select **Validate and save**. In VS Code, JetBrains Copilot, WorkBuddy and ZCode, select the new model in the app as well.

| Choose a model for Claude Code | Add a custom provider |
| --- | --- |
| ![Claude Code configuration](docs/screenshots/agent.en.png) | ![Provider form in dark mode](docs/screenshots/provider.en.png) |

## Manage settings and sync

* **Edit or restore a file.** In **Agent configuration**, choose an agent and open the file. To undo the last write, select **Preview last backup**, review it and save. Edit YAML manually to preserve comments. Automatic writes for Qwen target version 1.x.
* **Assign resources.** Choose an agent and a resource in **Skills**, **MCP** or **Prompts**. Pica never uploads local skills or overwrites a skill with the same name. It keeps MCP entries you edited when you remove a server. Prompts append to the agent's global instructions. Only assign resources you trust.
* **Keep syncing in the background.** Pica syncs Magpie at startup and every five minutes while running. The first time you close the window, choose whether to quit or minimize to the tray and keep syncing. To change your choice, open **Settings** and look for **When closing the window**.
* **Remove a source.** Removing a source in **Saved sources** leaves agent files and credentials intact. To disable a key, revoke it with the service that issued it.

## Use the terminal

Run `pica` to open the interactive menu. To connect to Magpie with commands, replace the example URL with your server address and enter your key at the prompt. `remote` is the name you give this source.

```sh
pica add remote https://magpie.example.org
pica sync
pica search 'deepseek flash' --source remote --limit 20
```

| Task | Command |
| --- | --- |
| List supported providers and agents | `pica providers`, `pica agents` |
| List saved sources and resources | `pica sources`, `pica list` |
| Check the current Codex configuration | `pica status codex` |
| See all commands | `pica --help` |

`pica apply SOURCE AGENT KIND ID` writes directly without the desktop preview. Choose `model`, `skill`, `mcp`, `remove-mcp` or `prompt` for `KIND`.

## Protect your keys

Include `https://` in the address. Pica defaults to HTTP if you omit the scheme. The CLI hides your key as you type. You can also supply it through `PICA_KEY`.

**Keep `~/.pica/state.json`, agent configuration files, `.pica.bak` backups and screenshots of configuration previews private.** They can contain plaintext keys.
