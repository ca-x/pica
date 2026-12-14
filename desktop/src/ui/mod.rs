use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use nsh_icon_lucide::{Icon, Lucide};
use nsh_longbridge as lb;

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
        .variant(lb::ButtonVariant::Ghost)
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

pub fn picker(
    label: String,
    selected: Signal<String>,
    choices: impl Fn() -> Vec<String> + Copy + 'static,
) -> AnyElement {
    dynamic(move || {
        lb::select()
            .items(
                choices()
                    .into_iter()
                    .map(|item| lb::SelectItem::new(item.clone(), item))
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
pub fn mark(id: &str, bytes: &[u8]) -> AnyElement {
    let id = id.strip_suffix("-chat").unwrap_or(id);
    let id = if id == "chat" { "openai" } else { id };
    if !bytes.is_empty()
        && let Ok(mut reader) =
            ::image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()
    {
        let mut limits = ::image::Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(8 << 20);
        reader.limits(limits);
        if let Ok(icon) = reader.decode() {
            let icon = icon.thumbnail(48, 48).into_rgba8();
            return image(ImageSrc::rgba(icon.width(), icon.height(), icon.into_raw()))
                .w_6()
                .h_6()
                .into_element();
        }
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
    if let Some(svg) = icons!(
        "deepseek",
        "kimi",
        "minimax",
        "qwen",
        "doubao",
        "zhipu",
        "stepfun",
        "siliconflow",
        "tencent",
        "xiaomimimo",
        "longcat-color",
        "baidu",
        "ppio",
        "openai",
        "anthropic",
        "codex",
        "claude-color",
        "gemini-color",
        "opencode"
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

pub fn icon_action(
    glyph: Icon,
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
        .child(nsh_icon::icon(glyph).size(px(16.)))
        .into_element()
}

pub fn icon_trigger(glyph: Icon, label: String) -> impl IntoElement {
    lb::button()
        .variant(lb::ButtonVariant::Ghost)
        .icon_only(true)
        .accessibility_label(label.clone())
        .tooltip(lb::tooltip().child(text(label)))
        .child(nsh_icon::icon(glyph).size(px(16.)))
}
pub fn field(label: String, draft: Signal<String>, masked: bool) -> AnyElement {
    view()
        .gap_1()
        .child(text(label.clone()).text_sm())
        .child(input(label, draft, masked, false))
        .into_element()
}
pub fn search_box(label: String, draft: Signal<String>) -> AnyElement {
    input(label, draft, false, true)
}
fn input(label: String, draft: Signal<String>, masked: bool, hint: bool) -> AnyElement {
    lb::input()
        .masked(masked)
        .placeholder(if hint { label.clone() } else { String::new() })
        .accessibility_label(label)
        .value(move || Some(SharedString::from(draft.get())))
        .on_change(move |value: &String| draft.set(value.clone()))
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

pub fn agent_icon(id: &str) -> AnyElement {
    mark(
        match id {
            "claude" | "claude-desktop" => "claude-color",
            "gemini" => "gemini-color",
            other => other,
        },
        &[],
    )
}
