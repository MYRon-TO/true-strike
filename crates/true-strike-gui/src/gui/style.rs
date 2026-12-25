//! Shared visual style: palette, surfaces, text hierarchy, and action buttons.
//!
//! Every screen composes its surfaces from this module, so panels, headings and
//! actions keep the same look. All colors come from the palette below, a fixed
//! light scheme, so the GUI does not follow the system theme.

use iced::{
    Background, Border, Color, Font, Length, Pixels, Shadow, Theme, Vector, font,
    theme::{
        Style as WindowStyle,
        palette::{
            Background as Surfaces, Danger, Extended, Pair, Primary, Secondary, Success, Warning,
        },
    },
    widget::{Button, Column, Container, Text, button, container, float, text, text_input},
};

use super::Message;

pub(super) mod controls;
pub(super) mod results;

const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

/// Screen heading. Used once per screen.
const PAGE_TITLE_SIZE: f32 = 24.0;
/// Heading of a panel or of a grouped sub-section.
const SECTION_TITLE_SIZE: f32 = 18.0;
/// Supporting text next to form fields, stage rows and status lines.
const CAPTION_SIZE: f32 = 14.0;
/// Widest allowed feedback toast, so long messages still wrap.
const TOAST_MAX_WIDTH: f32 = 720.0;
/// Distance from the bottom edge that keeps the toast clear of the footer row.
const TOAST_BOTTOM_MARGIN: f32 = 60.0;
/// Corner radius of a panel.
const PANEL_RADIUS: f32 = 6.0;
/// Corner radius of an inset surface.
const INSET_RADIUS: f32 = 4.0;
/// Corner radius of a button or an input.
const CONTROL_RADIUS: f32 = 2.0;

// Fixed sRGB pairs from VisualDesign.md. Strong status colors are reserved
// for current whole-workpiece results and final destructive confirmations.
pub(super) const PAGE: Color = Color::from_rgb8(0xF2, 0xF5, 0xF7);
pub(super) const SURFACE: Color = Color::WHITE;
const SURFACE_RECESSED: Color = PAGE;
pub(super) const LINE: Color = Color::from_rgb8(0xD3, 0xDB, 0xE1);
pub(super) const LINE_STRONG: Color = Color::from_rgb8(0x69, 0x7A, 0x88);
pub(super) const TEXT: Color = Color::from_rgb8(0x19, 0x26, 0x30);
pub(super) const TEXT_SECONDARY: Color = Color::from_rgb8(0x47, 0x58, 0x66);
const TEXT_METADATA: Color = TEXT_SECONDARY;
pub(super) const PRIMARY: Color = Color::from_rgb8(0x15, 0x57, 0x91);
pub(super) const PRIMARY_SURFACE: Color = Color::from_rgb8(0xE7, 0xF1, 0xFC);
pub(super) const DANGER: Color = Color::from_rgb8(0xAA, 0x20, 0x26);
pub(super) const DANGER_SURFACE: Color = Color::from_rgb8(0xFD, 0xED, 0xEC);
pub(super) const WARNING: Color = Color::from_rgb8(0x85, 0x48, 0x00);
pub(super) const WARNING_SURFACE: Color = Color::from_rgb8(0xFF, 0xF3, 0xD6);
pub(super) const SUCCESS: Color = Color::from_rgb8(0x14, 0x64, 0x3F);
pub(super) const SUCCESS_SURFACE: Color = Color::from_rgb8(0xE9, 0xF6, 0xED);
const FOCUS: Color = PRIMARY;
const SELECTION: Color = PRIMARY_SURFACE;

/// Builds the fixed light theme of the GUI.
///
/// The palette sets the window background and the default text color. The extended
/// palette maps every iced slot to a palette value, so widgets this module does not
/// style itself keep the palette too: an input uses a `SURFACE` background with a
/// `LINE_STRONG` border, its focus outline is `FOCUS`, its selection is `SELECTION`,
/// and the structural lines of pick lists, sliders and scrollbars come from
/// `LINE` and `LINE_STRONG`.
pub(super) fn theme() -> Theme {
    Theme::custom_with_fn(
        "true-strike",
        iced::theme::Palette {
            background: PAGE,
            text: TEXT,
            primary: PRIMARY,
            success: SUCCESS,
            warning: WARNING,
            danger: DANGER,
        },
        |_| Extended {
            background: Surfaces {
                base: pair(SURFACE, TEXT),
                weakest: pair(SURFACE, TEXT),
                weaker: pair(SURFACE_RECESSED, TEXT),
                weak: pair(SURFACE, TEXT),
                neutral: pair(SURFACE_RECESSED, TEXT),
                strong: pair(LINE_STRONG, TEXT),
                stronger: pair(LINE, TEXT),
                strongest: pair(LINE, TEXT),
            },
            primary: Primary {
                base: pair(PRIMARY, SURFACE),
                weak: pair(SELECTION, TEXT),
                strong: pair(FOCUS, SURFACE),
            },
            secondary: Secondary {
                base: pair(TEXT_METADATA, SURFACE),
                weak: pair(PAGE, TEXT),
                strong: pair(TEXT, SURFACE),
            },
            success: Success {
                base: pair(SUCCESS, SURFACE),
                weak: pair(SUCCESS_SURFACE, SUCCESS),
                strong: pair(SUCCESS, SURFACE),
            },
            warning: Warning {
                base: pair(WARNING, SURFACE),
                weak: pair(WARNING_SURFACE, WARNING),
                strong: pair(WARNING, SURFACE),
            },
            danger: Danger {
                base: pair(DANGER, SURFACE),
                weak: pair(DANGER_SURFACE, DANGER),
                strong: pair(DANGER, SURFACE),
            },
            is_dark: false,
        },
    )
}

/// Default window style. The page background stays visible behind every screen.
pub(super) fn window_style() -> WindowStyle {
    WindowStyle {
        background_color: PAGE,
        text_color: TEXT,
    }
}

/// A background and text pair of the extended palette.
fn pair(color: Color, text_color: Color) -> Pair {
    Pair::new(color, text_color)
}

/// Surface that groups one panel of a screen.
pub(super) fn panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        text_color: Some(TEXT),
        border: Border {
            color: LINE,
            width: 1.0,
            radius: PANEL_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

/// Recessed surface for one list item, form group, or candidate block.
pub(super) fn inset_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE_RECESSED)),
        text_color: Some(TEXT),
        border: Border {
            color: LINE,
            width: 1.0,
            radius: INSET_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

/// Surface for the latest operation feedback.
pub(super) fn notice_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PRIMARY_SURFACE)),
        text_color: Some(TEXT),
        border: Border {
            color: PRIMARY,
            width: 1.0,
            radius: PANEL_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

/// Text in the given palette color.
fn colored(color: Color) -> impl Fn(&Theme) -> text::Style {
    move |_theme| text::Style { color: Some(color) }
}

/// Outline of the subtree of the selected expression node.
///
/// The tree shows depth with leading spaces alone, so the selected layer needs a
/// boundary that states where it starts and ends. Only a border is drawn: the
/// content keeps the surface of its parent.
pub(super) fn selection_outline_style(_theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: PRIMARY,
            width: 1.0,
            radius: INSET_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

fn label<'a>(value: impl Into<String>, size: f32, height: f32) -> Text<'a> {
    text(value.into())
        .size(size)
        .line_height(text::LineHeight::Absolute(Pixels(height)))
        .font(Font::DEFAULT)
        .shaping(text::Shaping::Advanced)
}

pub(super) fn page_title<'a>(value: impl Into<String>) -> Text<'a> {
    label(value, PAGE_TITLE_SIZE, 32.0)
        .font(SEMIBOLD)
        .style(colored(TEXT))
}

pub(super) fn section_title<'a>(value: impl Into<String>) -> Text<'a> {
    label(value, SECTION_TITLE_SIZE, 26.0)
        .font(SEMIBOLD)
        .style(colored(TEXT))
}

pub(super) fn body<'a>(value: impl Into<String>) -> Text<'a> {
    label(value, 16.0, 24.0).style(colored(TEXT))
}

pub(super) fn caption<'a>(value: impl Into<String>) -> Text<'a> {
    label(value, CAPTION_SIZE, 20.0).style(colored(TEXT_SECONDARY))
}

pub(super) fn muted<'a>(value: impl Into<String>) -> Text<'a> {
    caption(value)
}

pub(super) fn warning<'a>(value: impl Into<String>) -> Text<'a> {
    caption(value).style(colored(WARNING))
}

pub(super) fn error<'a>(value: impl Into<String>) -> Text<'a> {
    warning(value)
}

/// A completed local operation (e.g. saving) is not a workpiece verdict.
pub(super) fn success<'a>(value: impl Into<String>) -> Text<'a> {
    caption(value)
}

/// Text input that stays visible but reads as not editable.
pub(super) fn disabled_input_style(
    _theme: &Theme,
    _status: text_input::Status,
) -> text_input::Style {
    text_input::Style {
        background: Background::Color(SURFACE_RECESSED),
        border: Border {
            color: LINE,
            width: 1.0,
            radius: CONTROL_RADIUS.into(),
        },
        icon: TEXT_METADATA,
        placeholder: TEXT_METADATA,
        value: TEXT_SECONDARY,
        selection: SELECTION,
    }
}

/// Panel surface with a heading and its content.
pub(super) fn panel<'a>(
    title: impl Into<String>,
    content: impl Into<iced::Element<'a, Message>>,
) -> Container<'a, Message> {
    let heading: iced::Element<'a, Message> = section_title(title).into();
    let mut group = Column::new().spacing(8).width(Length::Fill);
    group = group.push(heading);
    group = group.push(content.into());
    plain_panel(group)
}

/// Panel surface without a heading.
pub(super) fn plain_panel<'a>(
    content: impl Into<iced::Element<'a, Message>>,
) -> Container<'a, Message> {
    container(content)
        .style(panel_style)
        .padding(controls::PANEL_PADDING)
        .width(Length::Fill)
}

/// Surface nested in a panel.
pub(super) fn inset<'a>(content: impl Into<iced::Element<'a, Message>>) -> Container<'a, Message> {
    container(content)
        .style(inset_style)
        .padding(8)
        .width(Length::Fill)
}

/// Floating banner that shows the latest operation feedback.
///
/// It is layered over the screen by [`iced::widget::Stack`], so it never
/// changes the layout of the content below it.
pub(super) fn toast<'a>(message: &'a str) -> iced::widget::Float<'a, Message> {
    float(
        container(text(message))
            .style(notice_style)
            .padding([8, 12])
            .max_width(TOAST_MAX_WIDTH),
    )
    .style(|_theme| iced::widget::float::Style {
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        shadow_border_radius: PANEL_RADIUS.into(),
    })
    .translate(|content, viewport| {
        Vector::new(
            viewport.center_x() - content.center_x(),
            viewport.y + viewport.height - TOAST_BOTTOM_MARGIN - content.height - content.y,
        )
    })
}

/// Button appearance from a background and a text color.
pub(super) fn button_style(background: Option<Color>, text_color: Color) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: CONTROL_RADIUS.into(),
        },
        ..button::Style::default()
    }
}

fn action_style(
    background: Option<Color>,
    foreground: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| match status {
        button::Status::Disabled => button_style(Some(PAGE), TEXT_SECONDARY),
        button::Status::Hovered | button::Status::Pressed => button_style(
            Some(if foreground == SURFACE {
                TEXT_SECONDARY
            } else {
                PAGE
            }),
            foreground,
        ),
        button::Status::Active => button_style(background, foreground),
    }
}

/// Action that represents one entry of a peer list, such as a camera device or
/// a stage row. The selected entry is the visually strongest one.
pub(super) fn choice_action(
    label: impl Into<String>,
    on_press: Option<Message>,
    selected: bool,
) -> Button<'static, Message> {
    controls::selectable(label, selected).on_press_maybe(on_press)
}

pub(super) fn row_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    if selected {
        action_style(Some(PRIMARY_SURFACE), PRIMARY)
    } else {
        action_style(Some(SURFACE), TEXT)
    }
}

pub(super) fn compact_action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    controls::action_button(label, controls::Action::Secondary)
        .padding([4, 8])
        .on_press_maybe(on_press)
}

pub(super) fn action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    controls::action_button(label, controls::Action::Secondary).on_press_maybe(on_press)
}

pub(super) fn primary_action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    controls::action_button(label, controls::Action::Primary).on_press_maybe(on_press)
}

pub(super) fn danger_action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    controls::action_button(label, controls::Action::ConfirmDestructive).on_press_maybe(on_press)
}

/// Keep the shutdown action distinct from inline destructive controls.
pub(super) fn exit_action(enabled: bool) -> Button<'static, Message> {
    controls::action_button("退出程序", controls::Action::ConfirmDestructive)
        .style(|_, status| {
            let red = match status {
                button::Status::Active => DANGER,
                button::Status::Hovered | button::Status::Pressed => {
                    Color::from_rgb8(0x83, 0x15, 0x1A)
                }
                button::Status::Disabled => return button_style(Some(PAGE), TEXT_SECONDARY),
            };
            button_style(Some(red), SURFACE)
        })
        .on_press_maybe(enabled.then_some(Message::Exit))
}
