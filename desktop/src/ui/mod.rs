use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use nsh_icon_lucide::{Icon, Lucide};
use nsh_longbridge as lb;

/// Widest a search field grows on wide windows.
const SEARCH_WIDTH: f32 = 520.;

pub fn nav_button(
    label: String,
    glyph: Icon,
    compact: bool,
    selected: bool,
    run: impl Fn() + 'static,
) -> AnyElement {
    let mut symbol = view().child(nsh_icon::icon(glyph).size(px(18.)));
    if !reduce_motion() {
        symbol = symbol
            .transition_transform()
            .duration(if glyph == Lucide::Settings {
                200.
            } else {
                140.
            })
            .ease_out()
            .group_hover(move |style| match glyph {
                Lucide::Settings => style.rotate(deg(30.)),
                Lucide::PanelLeftOpen => style.translate_x(px(2.)),
                Lucide::PanelLeftClose => style.translate_x(px(-2.)),
                Lucide::MessageSquare => style.translate_y(px(-2.)),
                Lucide::Puzzle => style.rotate(deg(-10.)),
                _ => style.scale(1.08),
            });
    }
    let button = lb::button()
        .variant(if selected {
            lb::ButtonVariant::Secondary
        } else {
            lb::ButtonVariant::Ghost
        })
        .selected(selected)
        .accessibility_label(label.clone())
        .on_press(move |_: &_| run());
    let row = if compact {
        button
            .icon_only(true)
            .tooltip(lb::tooltip().placement(Placement::Right).child(text(label)))
            .child(symbol)
    } else {
        button.child(
            view()
                .flex_1()
                .flex_row()
                .items_center()
                .gap_2()
                .child(symbol)
                .child(text(label)),
        )
    };
    view().group().child(row).into_element()
}

pub fn toolbar() -> nsh_core::element::View {
    view().flex_row().flex_wrap().items_center().gap_2()
}

pub fn with_pagination(
    pane: nsh_core::element::View,
    offset: Signal<usize>,
    start: usize,
    total: usize,
    size: usize,
) -> nsh_core::element::View {
    if total <= size {
        return pane;
    }
    let mut nav = toolbar().child(
        text(t!(
            "resource.range",
            total = total,
            first = start + 1,
            last = (start + size).min(total)
        ))
        .text_sm(),
    );
    if start > 0 {
        nav = nav.child(icon_action(
            Lucide::ChevronLeft,
            t!("resource.previous"),
            lb::ButtonVariant::Outline,
            move || offset.set(start.saturating_sub(size)),
        ))
    }
    if start + size < total {
        nav = nav.child(icon_action(
            Lucide::ChevronRight,
            t!("resource.next"),
            lb::ButtonVariant::Outline,
            move || offset.set(start + size),
        ))
    }
    pane.child(nav)
}

pub fn picker(
    label: String,
    selected: Signal<String>,
    choices: impl Fn() -> Vec<String> + Copy + 'static,
) -> AnyElement {
    labeled_picker(label, selected, move || {
        choices()
            .into_iter()
            .map(|item| (item.clone(), item))
            .collect()
    })
}
pub fn labeled_picker(
    label: String,
    selected: Signal<String>,
    choices: impl Fn() -> Vec<(String, String)> + Copy + 'static,
) -> AnyElement {
    dynamic(move || {
        lb::select()
            .items(
                choices()
                    .into_iter()
                    .map(|(value, label)| lb::SelectItem::new(value, label))
                    .collect::<Vec<_>>(),
            )
            .placeholder(label.clone())
            .accessibility_label(label.clone())
            .searchable(true)
            .cleanable(true)
            .value(move || {
                let value = selected.get();
                (!value.is_empty()).then(|| SharedString::from(value))
            })
            .on_change(move |value: &Option<SharedString>| {
                selected.set(value.as_ref().map(ToString::to_string).unwrap_or_default())
            })
    })
}
pub fn code(draft: Signal<SharedString>, language: &'static str) -> AnyElement {
    nsh_base::editor()
        .value(move || Some(draft.get()))
        .language(language)
        .on_change(move |value: &SharedString| draft.set(value.clone()))
        .soft_wrap(true)
        .font_size(px(14.))
        .flex_1()
        .into_element()
}
/// Renders a bundled SVG/PNG icon by id, or a letter tile when none matches.
/// Favicon bytes take precedence when provided.
pub fn mark(id: &str, bytes: &[u8]) -> AnyElement {
    let id = id.strip_suffix("-chat").unwrap_or(id);
    let id = if id == "chat" { "openai" } else { id };
    if let Some(rendered) = raster_mark(bytes) {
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
    .and_then(raster_mark)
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
        let logo = image(ImageSrc::svg_markup(svg)).w_6().h_6();
        if svg.contains("currentColor") {
            view()
                .w_6()
                .h_6()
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
            .w_6()
            .h_6()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(|| theme().muted)
            .child(text(id.chars().take(1).collect::<String>().to_uppercase()))
            .into_element()
    }
}

fn raster_mark(bytes: &[u8]) -> Option<AnyElement> {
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
            .w_6()
            .h_6()
            .into_element(),
    )
}

pub fn action(label: impl Into<String>, primary: bool, run: impl Fn() + 'static) -> AnyElement {
    let label = label.into();
    lb::button()
        .variant(if primary {
            lb::ButtonVariant::Default
        } else {
            lb::ButtonVariant::Outline
        })
        .accessibility_label(label.clone())
        .on_press(move |_: &_| run())
        .child(label)
        .into_element()
}

pub fn action_icon(
    glyph: Icon,
    label: impl Into<String>,
    primary: bool,
    run: impl Fn() + 'static,
) -> AnyElement {
    let label = label.into();
    lb::button()
        .variant(if primary {
            lb::ButtonVariant::Default
        } else {
            lb::ButtonVariant::Outline
        })
        .accessibility_label(label.clone())
        .on_press(move |_: &_| run())
        .child(nsh_icon::icon(glyph).size(px(16.)))
        .child(label)
        .into_element()
}

/// A short lift and fade for content that replaces other content on a switch.
pub fn switch_in() -> Motion {
    let spec = MotionSpec::new(KeyframeTiming::new(180.0).easing(Easing::EaseOut))
        .values(MotionChannel::Opacity, [0.0, 1.0])
        .values(MotionChannel::TranslateY, [6.0, 0.0]);
    motion().entering(spec)
}

/// A connected single-choice segmented control that exposes radio-group semantics.
pub fn choices(
    label: impl Into<String>,
    value: impl Fn() -> String + 'static,
    options: Vec<(String, String)>,
    change: impl Fn(String) + 'static,
) -> AnyElement {
    let mut group = lb::toggle_group()
        .variant(lb::ToggleVariant::Outline)
        .role(Some(AccessibilityRole::Radiogroup))
        .accessibility_label(label.into())
        .value(move || Some(vec![SharedString::from(value())]))
        .on_change(move |values: &Vec<SharedString>| {
            if let Some(first) = values.first() {
                change(first.to_string());
            }
        });
    for (id, text) in options {
        group = group.child(lb::toggle_group_item().value(id).child(text));
    }
    group.into_element()
}

pub fn disclosure(label: String, collapsed: bool, toggle: impl Fn() + 'static) -> AnyElement {
    lb::button()
        .variant(lb::ButtonVariant::Ghost)
        .accessibility_label(label.clone())
        .on_press(move |_: &_| toggle())
        .child(
            nsh_icon::icon(if collapsed {
                Lucide::ChevronRight
            } else {
                Lucide::ChevronDown
            })
            .size(px(16.)),
        )
        .child(label)
        .into_element()
}

pub fn primary_icon_action(glyph: Icon, label: String, run: impl Fn() + 'static) -> AnyElement {
    lb::button()
        .variant(lb::ButtonVariant::Default)
        .accessibility_label(label.clone())
        .on_press(move |_: &_| run())
        .child(nsh_icon::icon(glyph).size(px(16.)))
        .child(label)
        .into_element()
}

/// An icon-only action button with a tooltip and an accessible name.
pub fn icon_action(
    glyph: Icon,
    label: impl Into<String>,
    variant: lb::ButtonVariant,
    run: impl Fn() + 'static,
) -> AnyElement {
    icon_element_action(nsh_icon::icon(glyph).size(px(14.)), label, variant, run)
}

/// An icon-only action button whose glyph is a caller-provided element.
pub fn icon_element_action(
    glyph: impl IntoElement,
    label: impl Into<String>,
    variant: lb::ButtonVariant,
    run: impl Fn() + 'static,
) -> AnyElement {
    let label = label.into();
    lb::button()
        .variant(variant)
        .icon_only(true)
        .accessibility_label(label.clone())
        .tooltip(lb::tooltip().child(text(label)))
        .on_press(move |_: &_| run())
        .child(glyph)
        .into_element()
}

/// A popover trigger shown as a ghost icon button with a tooltip and accessible name.
pub fn icon_trigger(glyph: Icon, label: String) -> impl IntoElement {
    lb::button()
        .variant(lb::ButtonVariant::Ghost)
        .icon_only(true)
        .accessibility_label(label.clone())
        .tooltip(lb::tooltip().child(text(label)))
        .child(nsh_icon::icon(glyph).size(px(14.)))
}
pub fn field(label: String, draft: Signal<String>, masked: bool) -> AnyElement {
    field_with_submit(label, draft, masked, || {})
}

pub fn field_with_submit(
    label: String,
    draft: Signal<String>,
    masked: bool,
    submit: impl Fn() + 'static,
) -> AnyElement {
    view()
        .gap_1()
        .child(text(label.clone()).text_sm())
        .child(
            lb::input()
                .masked(masked)
                .accessibility_label(label)
                .value(move || Some(SharedString::from(draft.get())))
                .on_change(move |value: &String| draft.set(value.clone()))
                .on_submit(move |_: &String| submit()),
        )
        .into_element()
}
/// A labeled search field with a persistent search icon, capped on wide windows.
pub fn search_box(label: String, draft: Signal<String>) -> AnyElement {
    search_box_submit(label, draft, true, || {})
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

pub fn search_box_submit(
    label: String,
    draft: Signal<String>,
    focus_shortcut: bool,
    submit: impl Fn() + 'static,
) -> AnyElement {
    let field = component_ref::<lb::Input>();
    if focus_shortcut {
        bind_shortcut("mod+f", move || {
            if let Some(input) = field.api::<lb::InputApi>() {
                input.focus();
            }
        });
    }
    view()
        .w_full()
        .max_w(px(SEARCH_WIDTH))
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text(t!("search.label"))
                .text_sm()
                .text_color(|| theme().muted_foreground),
        )
        .child(
            lb::input_group()
                .flex_1()
                .child(lb::input_group_addon().child(nsh_icon::icon(Lucide::Search).size(px(14.))))
                .child(
                    lb::input()
                        .component_ref(&field)
                        .on_submit(move |_: &String| submit())
                        .placeholder(label.clone())
                        .accessibility_label(label)
                        .value(move || Some(SharedString::from(draft.get())))
                        .on_change(move |value: &String| draft.set(value.clone())),
                ),
        )
        .into_element()
}
pub fn heading(label: impl Into<String>) -> AnyElement {
    text(label.into()).text_size(px(22.)).into_element()
}
pub fn toggle(label: String, enabled: Signal<bool>) -> AnyElement {
    checkbox(
        label,
        move || enabled.get(),
        move |value| enabled.set(value),
    )
}
pub fn checkbox(
    label: String,
    checked: impl Fn() -> bool + 'static,
    change: impl Fn(bool) + 'static,
) -> AnyElement {
    lb::checkbox()
        .checked(checked)
        .on_change(move |value: &bool| change(*value))
        .child(text(label))
        .into_element()
}

/// The brand mark for an agent id, falling back to a generic agent glyph.
pub fn agent_icon(id: &str) -> AnyElement {
    mark(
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
    )
}
