# Pica

**English** · [简体中文](README.zh-CN.md) · [Downloads](https://github.com/ca-x/pica/releases)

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

Select a [desktop release](https://github.com/ca-x/pica/releases?q=desktop-v) or [CLI release](https://github.com/ca-x/pica/releases?q=cli-v), then download the archive for your system under Assets.

| System | Desktop app | CLI |
| --- | --- | --- |
| Windows x86_64 | `pica-desktop-windows-x86_64.tar.gz` | `pica-windows-x86_64.tar.gz` |
| macOS on Apple silicon | `pica-desktop-macos-aarch64.tar.gz` | `pica-macos-aarch64.tar.gz` |
| Linux x86_64 | `pica-desktop-linux-x86_64.tar.gz` | `pica-linux-x86_64.tar.gz` |

Extract the archive and open `pica-desktop`. For the CLI, run `./pica` in the extracted folder. On Windows, run `.\pica.exe` in PowerShell.

### Build the desktop app

Building requires Rust, NSH 0.11.1 and platform development libraries. The standalone executable embeds the compiled TSX. No Node.js, NSH CLI or separate JS files are needed at runtime. Linux still requires system libraries including GTK 4.

```sh
cd desktop
nsh check
nsh build --release
cargo test --release --locked --features standalone
cargo build --release --locked --features standalone
```

## Update Pica

Desktop (`desktop-vX.Y.Z` → `pica-desktop-bin`) and CLI (`cli-vX.Y.Z` → `pica-bin`) release independently and check their own stable versions. **If upgrading from v0.2.23 or an earlier combined release, download your client manually once or use AUR.**

The desktop app and interactive terminal check at startup and ask before installing by default. In **About → Automatic updates**, disable checks or opt into automatic download, installation and restart. NSH handles packaged apps. Standalone builds verify the platform archive against SHA-256 before replacing the executable. Update package-managed installations using their original package manager.

Both apps share update preferences. Use an HTTP, HTTPS, SOCKS5 or SOCKS5H proxy or leave it blank for system defaults. When GitHub CLI is signed in, Pica uses its github.com token only for GitHub API checks. Pica does not store the token or send it to download hosts.

```sh
pica update --check                         # Check only
pica update                                 # Update the terminal executable
pica update --proxy http://127.0.0.1:7890   # Save an update proxy
pica update --proxy ""                      # Restore proxy defaults
pica update --auto install                  # Check and install automatically
pica update --auto on                       # Check and ask before installing
pica update --auto off                      # Disable startup checks
```

## Set up your first model

Open **Providers → Add provider** and choose Magpie, a vendor preset or a custom endpoint. Enter the HTTPS address and key. For custom endpoints, choose OpenAI Responses, Chat Completions, Anthropic Messages or Google Gemini. Leave the model ID blank to fetch the list, or enter an ID if your provider doesn't offer a list.

Select **Save provider** to save locally. Pica fetches the website icon and discovers models in the background. **Automatically sync available MCP servers, skills and prompts** is on by default for new providers. Pica syncs each supported Magpie resource endpoint independently. Clear the checkbox for models only.

| Connect a provider and choose what to sync | Search models and pin favorites |
| --- | --- |
| ![Magpie sync options](docs/screenshots/provider.en.png) | ![Model catalog](docs/screenshots/models.en.png) |

1. In **Models**, search by model name, alias or provider. For a large catalog, pick a source first. Mark frequent choices as favorites.
2. Select **Configure agent** next to the model and choose your agent. Codex needs a Responses endpoint. To verify that a model can reply, select **Test** and confirm the protocol. This sends one short request and may incur charges.
3. Check the agent, source and model. Select **Switch** to back up the existing configuration and write the model. For clients with a local catalog, including Codex, OpenCode and Pi, Pica syncs the active source’s models and sets your selection as the default. In VS Code, JetBrains Copilot, WorkBuddy and ZCode, select the new model in the app as well.
4. Agents group models by source by default. Pick a model and select **Configure** to edit the model and supported reasoning, role or permission settings together. The current-model card shows **Thinking level** and saves a change immediately with a backup; select **Model settings** for the remaining options. Select **Edit current configuration** for the detected source. Search or turn off **Group by source** for individual results.
5. For manual clients, open **Connection details** and enter the model ID, matching endpoint and key in the client. For export-only clients, import the generated file. To inspect files before switching, open **Advanced configuration** and select **Preview** next to the model.

**Codex list out of date?** After upgrading, choose **Configure** → **Save and switch** for the current model to populate `~/.codex/pica-model-catalog.json` via `model_catalog_json`. Pica leaves a user-managed catalog untouched.

- Reopening a terminal may reuse the shared daemon’s startup list. Run `codex --no-daemon` and type `/model` (not `/models`) to check the new list without disturbing other tasks.
- When Pica detects a potentially stale list, choose **Restart Codex daemon** in the desktop app or under **Agents → Codex** in the TUI. Read the warning and confirm (uppercase `R` in the TUI). Pica never restarts it automatically. `codex app-server daemon restart` targets only the shared daemon for that `CODEX_HOME`, not every Codex process, but connected sessions may disconnect and running or queued tasks may be interrupted. Wait for them to finish, then restart and reopen Codex. IDEs using their own backend need a separate restart.

| Choose a model for Codex | Review the configuration with a placeholder key |
| --- | --- |
| ![Select GPT-5.4](docs/screenshots/agent.en.png) | ![Codex configuration preview](docs/screenshots/preview.en.png) |

**Model settings for other clients**

- **Pi**: Enabling thinking also sets `reasoning` on the selected model in `models.json` and adds `thinkingLevelMap` entries for `xhigh` or `max` as needed. The model and endpoint must support the requested level. Pica reports a conflict rather than overriding an explicit opt-out.
- **OpenCode**: Check whether `enabled_providers` or `disabled_providers` excludes `pica`. If you use `opencode.jsonc`, edit it manually to keep your comments.

## Choose agents and features on desktop

Open **Settings → Apps and features**. All agents and features are enabled by default.

- **Choose agents**: keep just the current agent or search by name or ID. At least one agent must stay enabled. Pica Desktop skips disabled agents when reading configuration, assigning resources and updating installed skills. Agents that share a skills directory still see the same files.
- **Provider switching only**: pick an agent and a model in **Switch providers**, then select **Switch**. Use **Manage providers** to add or edit a connection. The action for a manual or export-only agent still shows connection details or creates an import file.
- **Enable all features** restores the full interface without changing your agent list. You can also toggle model browsing and tests, advanced editing, skills, MCP and prompts separately. These choices don’t delete configurations or stop provider library refreshes.

## Find and assign skills

In **Skills**, search skills.sh by keyword or enter `owner/repo` or a public GitHub or GitLab repository URL. **Add to library** downloads the skill without changing any agent. Check the source and contents before assigning it.

![Find Rust skills online](docs/screenshots/find.en.png)

1. Click **Select**. Mark individual skills, a source or all matching results. Choose **By agent**, check the targets, click **Enable** and confirm.
2. Click a skill name to expand its description. Checked agent icons show enabled assignments; faded icons show available agents. Click an icon to toggle the assignment. **All** targets agents with detected configuration directories. Pica writes to shared directories once. Disabling only removes unmodified copies managed by Pica.
3. In **Settings**, turn on **Symbolic link** to link new installs and updates; copying is the default. Links to the same version share edits. On Windows the desktop app requests administrator rights at launch so links work without Developer Mode; if linking is still unavailable, Pica copies instead.

| Choose skills and agents | Check assignments and update skills |
| --- | --- |
| ![Select multiple agents](docs/screenshots/batch.en.png) | ![Skill library with agent icons](docs/screenshots/skills.en.png) |

## Manage settings and sync

* **Desktop style.** In **Settings → Interface and language → Style**, choose **Pica** (default) or [**Omarchy**](https://github.com/native-shell/nsh-omarchy). **Follow Omarchy** tracks local palette changes and starts with Tokyo Night if no palette is available. **Light** (Flexoki Light) and **Dark** (Tokyo Night) work without an Omarchy installation.
* **Edit or restore a file.** In **Agent configuration**, choose an agent and open the file under **Advanced configuration**. To undo the last write, select **Preview last backup**, review it and save. Edit YAML manually to preserve comments. Automatic writes for Qwen target version 1.x.
* **Assign resources.** Choose an agent and a resource in **Skills**, **MCP** or **Prompts**. Pica keeps local skills on your machine and preserves matching names by default. It keeps MCP entries you edited when you remove a server. Prompts append to the agent's global instructions. Only assign resources you trust.
* **Manage skills for one agent.** Select an agent in **Agent configuration** and click **Installed skills** to see its skill directory and installed copies. Search by name or source, or open **Available** to install a skill for this agent. Click **Select** to check several skills and remove assignments or delete local copies together.
* **Update skills.** Sync refreshes the library, not installed copies. Select **Update skill** next to the skill name and confirm the agent list to update all outdated managed copies of that skill. Alternatively, enable **Auto-update installed skills** in Settings so a full sync updates unmodified Pica-managed copies automatically (press `u` on the terminal Skills page to toggle). Pica backs up managed copies in `~/.pica/skill-backups` before an update or removal and protects local edits and unrelated copies. Select a locked agent icon to manage the existing files in place, replace them with the source version, or move the local skill to the backup directory. Changes affect all agents sharing that skill directory.
* **Automatic sync.** By default, the desktop app refreshes discovered models and enabled resources for Magpie and custom providers at startup and every five minutes. Manually entered models stay unchanged. In **Settings → Automatic sync**, turn on automatic sync and choose 1, 5, 15, 30 or 60 minutes, or leave it off and use **Sync now**. **Startup and window** shows login status and lets you minimize to the tray to keep syncing.
* **Remove a provider.** Removing a provider leaves agent files and credentials intact. To disable a key, revoke it with the service that issued it.

* **About Pica.** Open **About** in the sidebar to see the installed version, check for updates, read release notes or report an issue.

## Use the terminal

Run `pica` in a terminal. Press `l` to switch between English and Chinese. This saves the shared desktop and terminal language. `PICA_LANG` overrides it at startup. Use `1` through `6` or `Tab` to switch tabs, `↑` `↓` or `j` `k` to move, `/` to search and the arrow keys to browse results. Press `Enter` to select, `Esc` to clear the filter, `?` for shortcuts or `q` to quit. Scroll long dialogs with `↑` `↓` and close them with `Esc`.

Press `/` to search for several keywords. Use `Ctrl+U` to clear, `Ctrl+W` to delete the previous word and `Ctrl+N/P` to move through results. Press Enter to keep the filter.

- On Models, Skills and Agents, use `Space` to toggle one row, `A` to mark all filtered rows and `I` to invert the filtered selection. Other marks persist. On Models, `f` stars the selection or clears its stars if all are starred.
- On Models or Skills, press `@`, search for an agent, press Enter to review and `y` to confirm. This applies the highlighted model or the pending additions in single-agent mode, falling back to the highlighted skill. Resolve pending removals before quick apply. Esc restores the original search position.

![Terminal model browser and keyboard shortcuts](docs/screenshots/tui.en.png)

Press `n` to add a provider in the terminal. Type its number or search by name, then press Enter. Use `s` to sync and `f` to favorite a model. Tab `2` shows detected agent directories and configuration files. Press `i` for paths or `e` to edit. Press Enter on an agent to open its settings, switch to a model that agent supports, or change its thinking level; model switches are written after preview confirmation and thinking levels save immediately with a backup. Press `t` on Agents for the thinking-level picker directly. Model configuration previews also show the current thinking level.

### Assign skills in the terminal

- **One agent.** Press `4` for Skills, then `a` to choose an agent. Search with `/`, type `pi` and press Enter. The header shows the installed count. Space toggles a checkbox, `+` marks an addition and `-` marks a removal. Press `x` to reset this agent’s changes. Each agent keeps its own draft for this session.
- **Review changes.** Press `b` to preview additions, removals and the target directory. Confirm with `y` or return with `n`. Pica backs up and removes only unmodified copies it manages. Local edits and manual installs are preserved.
- **Multiple agents.** Press `m` on Skills, mark skills, press `b` to choose agents, then `b` to review and `y` to apply. Both steps support search, Space, `A` to select filtered rows and `I` to invert them. Only missing skills are installed. The preview identifies the source of each local copy. Shared folders are written once. Press `m` to leave this mode.

To connect to Magpie with commands, replace the example URL with your server address and enter your key at the prompt. `remote` is the name you give this source.

```sh
pica add remote https://magpie.example.org
pica probe remote
pica sync
pica search 'deepseek flash' --source remote --limit 20
pica find-skills rust
pica install-skill apollographql/skills rust-best-practices
```

| Task | Command |
| --- | --- |
| List supported providers and agents | `pica providers`, `pica agents` |
| List saved sources and resources | `pica sources`, `pica list` |
| Check the current Codex configuration | `pica status codex` |
| Check a custom provider and enable both resource types | `pica probe custom --mcp --library` |
| Send one potentially billable test request | `pica test remote MODEL_ID --protocol gemini` |
| Adjust Codex thinking level | `pica set codex effort high` |
| Show connection details without the key | `pica connection remote AGENT MODEL_ID` |
| See all commands | `pica --help` |

`pica apply SOURCE AGENT KIND ID` writes directly without the desktop preview. Choose `model`, `skill`, `update-skill`, `remove-skill`, `mcp`, `remove-mcp` or `prompt` for `KIND`. Use **Connection details** for clients configured in-app. Zoo Code and Infinitary require importing the generated file.

## Protect your keys

Include `https://` in the address. Pica defaults to HTTP if you omit the scheme. The CLI hides your key as you type. You can also supply it through `PICA_KEY`.

**Keep `~/.pica/state.json`, agent configuration files, `.pica.bak` backups and screenshots of configuration previews private.** They can contain plaintext keys.
