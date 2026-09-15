//! Shared visual style: palette, surfaces, text hierarchy, and action buttons.
//!
//! Every screen composes its surfaces from this module, so panels, headings and
//! actions keep the same look. All colors come from the palette below, a fixed
//! light scheme, so the GUI does not follow the system theme.

use iced::{
    Background, Border, Color, Length, Shadow, Theme, Vector,
    theme::{
        Style as WindowStyle,
        palette::{
            Background as Surfaces, Danger, Extended, Pair, Primary, Secondary, Success, Warning,
        },
    },
    widget::{Button, Column, Container, Text, button, container, float, text, text_input},
};

use super::Message;

/// Screen heading. Used once per screen.
const PAGE_TITLE_SIZE: f32 = 24.0;
/// Heading of a panel or of a grouped sub-section.
const SECTION_TITLE_SIZE: f32 = 17.0;
/// Supporting text next to form fields, stage rows and status lines.
const CAPTION_SIZE: f32 = 13.0;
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

/// Page background.
const PAGE: Color = Color::from_rgb8(0xF0, 0xF2, 0xF1);
/// Panels, tables and inputs.
pub(super) const SURFACE: Color = Color::from_rgb8(0xFF, 0xFF, 0xFF);
/// Table headers, inset regions, read-only fields and code blocks.
const SURFACE_RECESSED: Color = Color::from_rgb8(0xE4, 0xE8, 0xE6);
/// Structural lines and table row lines.
const LINE: Color = Color::from_rgb8(0xC9, 0xD1, 0xCE);
/// Strong structural lines and input borders.
const LINE_STRONG: Color = Color::from_rgb8(0x9B, 0xA7, 0xA3);
/// Primary text.
const TEXT: Color = Color::from_rgb8(0x10, 0x16, 0x19);
/// Secondary text and body copy.
const TEXT_SECONDARY: Color = Color::from_rgb8(0x46, 0x54, 0x5A);
/// Meta information, field labels and timestamps.
const TEXT_METADATA: Color = Color::from_rgb8(0x63, 0x70, 0x77);
/// Links, primary actions, selected states and unread markers.
const PRIMARY: Color = Color::from_rgb8(0x1D, 0x4E, 0x77);
/// Hovered primary actions.
const PRIMARY_HOVER: Color = Color::from_rgb8(0x16, 0x3D, 0x5E);
/// Selected row background and informational notice background.
const PRIMARY_SURFACE: Color = Color::from_rgb8(0xE3, 0xEB, 0xF2);
/// Link underlines and primary borders.
const PRIMARY_BORDER: Color = Color::from_rgb8(0xA8, 0xC0, 0xD4);
/// High attention, failure and irreversible operations.
pub(super) const DANGER: Color = Color::from_rgb8(0xA8, 0x2A, 0x1E);
/// Hovered destructive operations.
const DANGER_HOVER: Color = Color::from_rgb8(0x8C, 0x22, 0x18);
/// Danger notice background and failed row background.
pub(super) const DANGER_SURFACE: Color = Color::from_rgb8(0xF7, 0xE7, 0xE4);
/// States that need attention.
pub(super) const WARNING: Color = Color::from_rgb8(0x8A, 0x64, 0x10);
/// Warning notice background.
pub(super) const WARNING_SURFACE: Color = Color::from_rgb8(0xF6, 0xEE, 0xDC);
/// Successful operations and available resources.
pub(super) const SUCCESS: Color = Color::from_rgb8(0x1F, 0x6B, 0x3F);
/// Success notice background.
pub(super) const SUCCESS_SURFACE: Color = Color::from_rgb8(0xE5, 0xEF, 0xE8);
/// Focus outline, and the border of a hovered or focused control.
const FOCUS: Color = PRIMARY;
/// Text selection.
const SELECTION: Color = Color::from_rgb8(0xD3, 0xE0, 0xEC);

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
                weak: pair(TEXT_SECONDARY, TEXT),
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
                strong: pair(DANGER_HOVER, SURFACE),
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
            color: PRIMARY_BORDER,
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

/// Screen heading text.
pub(super) fn page_title<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into())
        .size(PAGE_TITLE_SIZE)
        .style(colored(TEXT))
}

/// Panel or sub-section heading text.
pub(super) fn section_title<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into())
        .size(SECTION_TITLE_SIZE)
        .style(colored(TEXT))
}

/// Body text in the secondary color.
pub(super) fn body<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into()).style(colored(TEXT_SECONDARY))
}

/// Supporting text in the secondary color.
pub(super) fn caption<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into())
        .size(CAPTION_SIZE)
        .style(colored(TEXT_SECONDARY))
}

/// Supporting text in the metadata color.
pub(super) fn muted<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into())
        .size(CAPTION_SIZE)
        .style(colored(TEXT_METADATA))
}

/// Supporting text for a state that needs attention but is not a failure.
pub(super) fn warning<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into())
        .size(CAPTION_SIZE)
        .style(colored(WARNING))
}

/// Supporting text for a failure reason.
pub(super) fn error<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into()).size(CAPTION_SIZE).style(colored(DANGER))
}

/// Supporting text for a completed operation.
pub(super) fn success<'a>(label: impl Into<String>) -> Text<'a> {
    text(label.into())
        .size(CAPTION_SIZE)
        .style(colored(SUCCESS))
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
        .padding(12)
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
fn button_style(background: Option<Color>, text_color: Color) -> button::Style {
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

/// Style of an action that carries its own surface color. A disabled action falls
/// back to the recessed surface and metadata text.
fn filled(
    background: Color,
    hovered: Color,
    text_color: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (background, text_color) = match status {
            button::Status::Hovered => (Some(hovered), text_color),
            button::Status::Disabled => (Some(SURFACE_RECESSED), TEXT_METADATA),
            button::Status::Active | button::Status::Pressed => (Some(background), text_color),
        };
        button_style(background, text_color)
    }
}

/// Style of an action that stays on the surface of its parent and only takes a
/// background while it is pointed at.
fn quiet(
    text_color: Color,
    hovered_text_color: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (background, text_color) = match status {
            button::Status::Hovered | button::Status::Pressed => {
                (Some(PRIMARY_SURFACE), hovered_text_color)
            }
            button::Status::Disabled => (None, TEXT_METADATA),
            button::Status::Active => (None, text_color),
        };
        button_style(background, text_color)
    }
}

/// Action that represents one entry of a peer list, such as a camera device or
/// a stage row. The selected entry is the visually strongest one.
pub(super) fn choice_action(
    label: impl Into<String>,
    on_press: Option<Message>,
    selected: bool,
) -> Button<'static, Message> {
    button(text(label.into()))
        .padding([5, 10])
        .style(row_style(selected))
        .on_press_maybe(on_press)
}

/// Button style for a full-width selectable row. The selected row takes the
/// selection background, the other rows stay on the surface of their panel.
pub(super) fn row_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if selected {
            filled(PRIMARY_SURFACE, PRIMARY_BORDER, PRIMARY)(theme, status)
        } else {
            filled(SURFACE, SURFACE_RECESSED, TEXT)(theme, status)
        }
    }
}

/// Compact action inside a dense row, such as stage ordering or node editing.
pub(super) fn compact_action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    button(label)
        .padding([3, 8])
        .style(quiet(PRIMARY, PRIMARY_HOVER))
        .on_press_maybe(on_press)
}

/// Panel-level action that is not the main action of the screen.
pub(super) fn action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    button(label)
        .padding([5, 12])
        .style(filled(LINE, LINE_STRONG, TEXT))
        .on_press_maybe(on_press)
}

/// Main action of the screen or panel.
pub(super) fn primary_action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    button(label)
        .padding([5, 12])
        .style(filled(PRIMARY, PRIMARY_HOVER, SURFACE))
        .on_press_maybe(on_press)
}

/// Action that discards or removes existing data.
pub(super) fn danger_action<'a>(label: &'a str, on_press: Option<Message>) -> Button<'a, Message> {
    button(label)
        .padding([3, 8])
        .style(filled(DANGER, DANGER_HOVER, SURFACE))
        .on_press_maybe(on_press)
}
