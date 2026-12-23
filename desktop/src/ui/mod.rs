use base64::{Engine, engine::general_purpose::STANDARD};
use nsh_base::theme;

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

#[derive(Debug, Clone, PartialEq, Props)]
pub struct MarkProps {
    /// Registered icon name.
    pub name: Prop<SharedString>,
    /// Resolve an Agent alias rather than a provider name.
    #[prop(default = false)]
    pub agent: Prop<bool>,
    /// Artwork edge in logical pixels.
    #[prop(default = 24.)]
    pub size: Prop<f32>,
    /// Cached PNG or ICO, encoded as base64.
    #[prop(default = "".into())]
    pub favicon: Prop<SharedString>,
}

pub fn favicon(source: &pica::Source) -> String {
    STANDARD.encode(&source.favicon)
}

/// Embedded provider and Agent artwork. No network request at render time.
#[component]
pub fn Mark(props: MarkProps) -> impl IntoElement {
    let MarkProps {
        name,
        agent,
        size,
        favicon,
    } = props;
    dynamic(move || {
        let edge = px(size.get());
        if agent.get() {
            agent_icon(&name.get(), edge)
        } else {
            artwork(
                &name.get().to_ascii_lowercase(),
                &STANDARD
                    .decode(favicon.get().as_bytes())
                    .unwrap_or_default(),
                edge,
            )
        }
    })
}
/// Renders a bundled SVG/PNG icon by id, or a letter tile when none matches.
/// Favicon bytes take precedence when provided.
fn artwork(id: &str, bytes: &[u8], edge: Points) -> AnyElement {
    let id = id.strip_suffix("-chat").unwrap_or(id);
    let id = if id == "chat" { "openai" } else { id };
    if let Some(rendered) = raster_mark(bytes, edge) {
        return rendered;
    }
    macro_rules! icons{($($name:literal),*)=>{match id{$($name=>Some(include_str!(concat!("../../icons/",$name,".svg")))),*,_=>None}}}
    let id = match id {
        "moonshot" => "kimi",
        "glm" | "zai" => "zhipu",
        "mimo" => "xiaomimimo",
        "dashscope" => "qwen",
        "volcengine" => "doubao",
        other => other,
    };
    macro_rules! pngs{($($name:literal),*)=>{match id{$($name=>Some(include_bytes!(concat!("../../icons/",$name,".png")) as &[u8])),*,_=>None}}}
    if let Some(rendered) = pngs!(
        "alma",
        "atomcode",
        "avibe",
        "cindy",
        "copilot-app",
        "crush",
        "hanako",
        "kun",
        "lody",
        "mothx",
        "nowledge-mem",
        "openbot",
        "orca",
        "pi-desktop",
        "popagent",
        "snow",
        "zcode",
        "zoo-code"
    )
    .and_then(|bytes| raster_mark(bytes, edge))
    {
        return rendered;
    }
    if let Some(svg) = icons!(
        "agent",
        "aionui",
        "air",
        "anthropic",
        "antigravity-color",
        "aside",
        "astrbot",
        "baidu",
        "bub",
        "cc-haha",
        "cherrystudio-color",
        "claude-color",
        "claudecode-color",
        "cline",
        "codebuddy-color",
        "codex",
        "codex-color",
        "commandcode",
        "craft-agents-color",
        "cursor",
        "deepseek",
        "deepseek-color",
        "deveco-color",
        "devin",
        "dim-color",
        "doubao",
        "empryo-color",
        "factory",
        "feynman",
        "fx",
        "gemini-color",
        "geminicli-color",
        "githubcopilot",
        "goose",
        "grok",
        "hermes",
        "infinitary-color",
        "jcode",
        "juggler",
        "kigi",
        "kimi",
        "kiro-color",
        "liveagent-color",
        "longcat-color",
        "meta-color",
        "mimocode",
        "minimax",
        "minimax-color",
        "miniq-color",
        "mistermorph-color",
        "mistral-color",
        "mu",
        "nanobot-color",
        "nextai-translator",
        "obsidian",
        "oi",
        "omo",
        "omp",
        "open-code-review",
        "openai",
        "openchamber",
        "openclaw",
        "opencode",
        "openmausbot-color",
        "paimon",
        "paseo",
        "penguin-color",
        "pi",
        "ppio",
        "prime-agent",
        "qoder",
        "qwen",
        "qwen-color",
        "qwenpaw",
        "raycast",
        "reasonix-color",
        "shelley-color",
        "siliconflow",
        "stepfun",
        "t3code",
        "tencent",
        "tinycast",
        "trae",
        "tuanjie-cowork-color",
        "vscode",
        "workbuddy-color",
        "wox",
        "xai",
        "xiaomimimo",
        "zed",
        "zhipu"
    ) {
        let logo = image(ImageSrc::svg_markup(svg)).w(edge).h(edge);
        if svg.contains("currentColor") {
            view()
                .w(edge)
                .h(edge)
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .bg(rgb(0xffffff))
                .child(logo)
                .into_element()
        } else {
            logo.into_element()
        }
    } else {
        view()
            .w(edge)
            .h(edge)
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(|| theme().muted)
            .child(text(id.chars().take(1).collect::<String>().to_uppercase()))
            .into_element()
    }
}

fn raster_mark(bytes: &[u8], edge: Points) -> Option<AnyElement> {
    let mut reader = ::image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = ::image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(8 << 20);
    reader.limits(limits);
    let icon = reader.decode().ok()?.thumbnail(48, 48).into_rgba8();
    Some(
        image(ImageSrc::rgba(icon.width(), icon.height(), icon.into_raw()))
            .w(edge)
            .h(edge)
            .into_element(),
    )
}
pub fn bind_shortcut(keys: &str, action: impl Fn() + 'static) {
    on_key_with(
        keys,
        nsh_core::element::KeyOptions {
            when: nsh_core::keymap::When::Always,
            ..Default::default()
        },
        move |_| action(),
    );
}

fn agent_icon(id: &str, edge: Points) -> AnyElement {
    artwork(
        match id {
            "codex" => "codex-color",
            "claude" => "claudecode-color",
            "opencode" => "opencode",
            "gemini" => "geminicli-color",
            "claude-desktop" => "claude-color",
            "grokbuild" => "xai",
            "openclaw" => "openclaw",
            "hermes" => "hermes",
            "pi" => "pi",
            "mcode" => "minimax-color",
            "kimi" => "kimi",
            "dsh" => "deepseek-color",
            "agy" => "antigravity-color",
            "omp" => "omp",
            "copilot" => "githubcopilot",
            "workbuddy" => "workbuddy-color",
            "codebuddy" => "codebuddy-color",
            "zcode" => "zcode",
            "qoder" => "qoder",
            "qoder-cn" => "qoder",
            "vscode" => "vscode",
            "vscode-insiders" => "vscode",
            "vscodium" => "vscode",
            "cursor" => "cursor",
            "zed" => "zed",
            "air" => "air",
            "air-ide" => "air",
            "copilot-jetbrains" => "githubcopilot",
            "qwen" => "qwen-color",
            "droid" => "factory",
            "nanobot" => "nanobot-color",
            "crush" => "crush",
            "goose" => "goose",
            "devin" => "devin",
            "fx" => "fx",
            "commandcode" => "commandcode",
            "workbuddy-ai" => "workbuddy-color",
            "kigi" => "kigi",
            "mimocode" => "mimocode",
            "deveco" => "deveco-color",
            "mu" => "mu",
            "primeagent" => "prime-agent",
            "stepcode" => "stepfun",
            "kimi-legacy" => "kimi",
            "omo" => "omo",
            "feynman" => "feynman",
            "atomcode" => "atomcode",
            "mothx" => "mothx",
            "pencil" => "agent",
            "openpencil" => "agent",
            "jcode" => "jcode",
            "miniq" => "miniq-color",
            "ocr" => "open-code-review",
            "nextai" => "nextai-translator",
            "paimon" => "paimon",
            "bub" => "bub",
            "morph" => "mistermorph-color",
            "kiro" => "kiro-color",
            "kirocrew" => "agent",
            "vibe" => "mistral-color",
            "oi" => "oi",
            "reasonix" => "reasonix-color",
            "paseo" => "paseo",
            "empryo" => "empryo-color",
            "t3code" => "t3code",
            "astrbot" => "astrbot",
            "craftagents" => "craft-agents-color",
            "avibe" => "avibe",
            "kun" => "kun",
            "muse" => "meta-color",
            "trae-cn" => "trae",
            "juggler" => "juggler",
            "cc-haha" => "cc-haha",
            "antigravity" => "antigravity-color",
            "openchamber" => "openchamber",
            "penguin" => "penguin-color",
            "aside" => "aside",
            "zoo-code" => "zoo-code",
            "ds-bot" => "deepseek-color",
            "ante" => "agent",
            "qwenpaw" => "qwenpaw",
            "cline" => "cline",
            "grok-app" => "grok",
            "openbot" => "openbot",
            "obsidian" => "obsidian",
            "tuanjie-cowork" => "tuanjie-cowork-color",
            "liveagent" => "liveagent-color",
            "raycast" => "raycast",
            "openmausbot" => "openmausbot-color",
            "hanako" => "hanako",
            "snow" => "snow",
            "claude-science" => "claude-color",
            "dim" => "dim-color",
            "cursor-local" => "cursor",
            "copilot-app" => "copilot-app",
            "infinitary" => "infinitary-color",
            "newmax" => "agent",
            "popagent" => "popagent",
            "pi-desktop" => "pi-desktop",
            "tinycast" => "tinycast",
            "wox" => "wox",
            "orca" => "orca",
            "nowledge-mem" => "nowledge-mem",
            "alma" => "alma",
            "shelley" => "shelley-color",
            "cindy" => "cindy",
            "aionui" => "aionui",
            "cherrystudio" => "cherrystudio-color",
            "lody" => "lody",
            _ => "agent",
        },
        &[],
        edge,
    )
}
