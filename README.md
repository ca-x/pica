# Pica

**English** · [简体中文](README.zh-CN.md) · [Download](https://github.com/ca-x/pica/releases/latest)

Pica is a Rust desktop app and CLI for syncing a remote Magpie catalog and configuring local AI agents. Agents connect directly to your remote endpoint. No local proxy or background service is required, even after you quit Pica.

![Models and providers with source, vendor and keyword filters](docs/screenshots/models.en.png)

| Select a Claude Code model and preview changes | Add a custom provider in dark mode |
| --- | --- |
| ![Agent configuration](docs/screenshots/agent.en.png) | ![Add provider](docs/screenshots/provider.en.png) |

Captured on Linux with sample sources. Click a screenshot for the full-size view.

## Run from source

Use stable Rust. The Linux desktop build needs GTK 4 development headers and pkg-config. The CLI does not require GTK.

```sh
cargo run --locked -- --help
cargo run --locked --manifest-path desktop/Cargo.toml
```

## Desktop

Start in **Saved sources** to connect Magpie or add a provider. Use the toggle beside Pica to collapse the sidebar. Hover over an icon for its name. Collapsing the sidebar keeps your current page and filters.

1. **Connect Magpie** with your server URL and key. MCP sync and the skills/prompt library can be disabled independently. Pica syncs at startup and every five minutes while running. The first time you close the window, choose whether to quit or minimize to the tray and keep syncing. Change this in **Settings → When closing the window**.
2. **Add a provider** using a preset or custom endpoint. Leave the model ID blank to discover available models. Under **Saved sources**, refresh, edit or remove a source. Removal does not revoke credentials or delete agent files.
3. **Find a model** using keywords, vendor filters or favorites. Select **Configure agent** to carry your selection into the agent page. Chat Completions and Responses are distinct protocols; chat-only providers are not offered for Codex writes.
4. **Review changes** before saving. Codex and Claude Code options modify the draft first. Pica checks all affected files for external changes before saving, including multi-file configurations for Gemini CLI, Pi and Copilot. The editor can also open the previous backup.

WorkBuddy, JetBrains Copilot, VS Code and ZCode require you to select the newly added model in the target app. Qwen writes target 1.x. Automatic YAML writes reserialize the file; edit manually to retain comments.

The NSH 0.9.0 desktop app supports English and Simplified Chinese, system/light/dark appearance, launch at login and update checks.

## Terminal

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

Run `pica` without arguments for the interactive menu. `pica add NAME URL --kind PLUGIN --replace` replaces an existing source explicitly. A blank key reuses credentials only if the plugin and URL are unchanged. Use `--fetch-icon` to retrieve a custom provider's site icon.

Use `pica list` to inspect resources. `pica apply SOURCE AGENT KIND ID` writes directly; supported kinds are `model`, `mcp`, `remove-mcp`, `prompt` and `skill`. Prompts append to global instructions. Modified MCP entries are protected from removal. Local skills are never uploaded or overwritten. Only apply resources you trust.

## Credentials and preferences

Enter the key at the hidden prompt or via `PICA_KEY`. Use HTTPS; URLs without a scheme default to HTTP. **Do not share `~/.pica/state.json`, agent configuration files or `.pica.bak` backups. They may contain plaintext credentials.**

Preferences live in `~/.pica/preferences.json`, translations in `desktop/locales`. CLI help and menus follow the desktop language unless overridden with `PICA_LANG=en` or `PICA_LANG=zh-CN`. Some backend messages are currently in Chinese.

## Verification

```sh
cargo test --locked
cargo test --locked --manifest-path desktop/Cargo.toml
```

Desktop tests run with NSH Headless in an isolated home. Manually dispatch **Build and release** to check binaries, NSH packages, `latest.json` and checksums for all three platforms without publishing. Only a pushed `vX.Y.Z` tag matching both Cargo package versions and `desktop/nsh.json` creates a GitHub release.

After a stable release, the AUR workflow verifies the Linux archives before publishing `pica-bin` and `pica-desktop-bin`. Use your package manager to update AUR installations.
