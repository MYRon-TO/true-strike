//! Stateless controls: callers own expansion, selection, validation and messages.
use super::*;
use iced::{
    Center, Element, Fill, Right,
    widget::{Space, column, row, rule, scrollable},
};

mod icon;
pub mod input;
pub use icon::{ICON_SIZE, Icon, icon_button};

pub const FIELD: f32 = 4.0;
pub const GROUP: f32 = 8.0;
pub const SUBGROUP: f32 = 12.0;
pub const SECTION: f32 = 20.0;
pub const INDENT: f32 = 16.0;
pub const PANEL_PADDING: [f32; 2] = [SUBGROUP, INDENT];
pub const BAR_HEIGHT: f32 = 40.0;
pub const CANVAS: Color = Color::from_rgb8(0x22, 0x29, 0x2E);

pub fn number<'a>(value: impl Into<String>) -> Text<'a> {
    body(value).font(Font::MONOSPACE)
}

#[derive(Clone, Copy)]
pub enum Badge {
    Neutral,
    Pending,
    And,
    Or,
    Not,
}

pub fn badge<'a, M: 'a>(value: impl Into<String>, tone: Badge) -> Container<'a, M> {
    let (foreground, background) = match tone {
        Badge::Neutral => (TEXT_SECONDARY, PAGE),
        Badge::Pending => (WARNING, WARNING_SURFACE),
        Badge::And => (Color::from_rgb8(0, 92, 98), Color::from_rgb8(219, 245, 244)),
        Badge::Or => (
            Color::from_rgb8(88, 49, 147),
            Color::from_rgb8(240, 232, 255),
        ),
        Badge::Not => (
            Color::from_rgb8(132, 47, 91),
            Color::from_rgb8(252, 230, 242),
        ),
    };
    container(caption(value).style(colored(foreground)))
        .padding([2, 6])
        .style(move |_| {
            container::background(background).border(iced::border::rounded(INSET_RADIUS))
        })
}

pub fn review_button<'a, M: Clone + 'a>(value: &str, tone: Badge, message: M) -> Button<'a, M> {
    button(
        row![badge(value, tone), label("复核", 14., 20.)]
            .spacing(FIELD)
            .align_y(Center),
    )
    .padding(FIELD)
    .style(action_style(None, PRIMARY))
    .on_press(message)
}

pub enum Action {
    Primary,
    Secondary,
    /// Supply the final verb and object, not a generic “确定”.
    ConfirmDestructive,
}

pub fn action_button<'a, M: Clone + 'a>(value: impl Into<String>, kind: Action) -> Button<'a, M> {
    let style = match kind {
        Action::Primary => action_style(Some(PRIMARY), SURFACE),
        Action::Secondary => action_style(None, PRIMARY),
        Action::ConfirmDestructive => action_style(None, DANGER),
    };
    button(label(value, 16.0, 24.0))
        .padding([4, 12])
        .style(style)
}

/// A disabled control always has a visible reason, independent of hover.
pub fn action<'a, M: Clone + 'a>(
    value: impl Into<String>,
    kind: Action,
    availability: Result<M, &'a str>,
) -> Element<'a, M> {
    let button = action_button(value, kind);
    match availability {
        Ok(message) => button.on_press(message).into(),
        Err(reason) => column![button, caption(reason)].spacing(GROUP).into(),
    }
}

pub fn selectable<'a, M: Clone + 'a>(value: impl Into<String>, selected: bool) -> Button<'a, M> {
    selectable_row(label(value, 16.0, 24.0), selected)
}

/// Only the row is selected; put any expanded detail outside the button.
pub fn selectable_row<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    selected: bool,
) -> Button<'a, M> {
    let mark = container(Space::new().width(3).height(32)).style(move |_| container::Style {
        background: selected.then_some(PRIMARY.into()),
        ..Default::default()
    });
    button(row![mark, container(content).padding([FIELD, GROUP])].align_y(Center))
        .padding(0)
        .style(row_style(selected))
}

pub fn separator<'a>() -> iced::widget::Rule<'a> {
    rule::horizontal(1).style(|theme| rule::Style {
        color: LINE,
        ..rule::default(theme)
    })
}

/// Only the body scrolls. The footer occupies layout space, never overlays it.
pub fn fixed_panel<'a, M: 'a>(
    header: impl Into<Element<'a, M>>,
    content: impl Into<Element<'a, M>>,
    footer: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let block = |item: Element<'a, M>| container(item).width(Fill).padding(PANEL_PADDING);
    container(column![
        block(header.into()),
        separator(),
        scrollable(block(content.into())).height(Fill),
        separator(),
        block(footer.into())
    ])
    .style(|_| container::background(SURFACE))
    .into()
}

/// `None` means collapsed. Summary (e.g. `caption("未提交")`) and errors stay
/// visible. Stack consecutive collapsed rows directly; separate open sections
/// with `SECTION` spacing in the parent.
pub fn section<'a, M: Clone + 'a>(
    title: impl Into<String>,
    toggle: M,
    summary: impl Into<Element<'a, M>>,
    problem: Option<&str>,
    content: Option<Element<'a, M>>,
) -> Element<'a, M> {
    let marker = if content.is_some() { "⌄" } else { "›" };
    let heading =
        button(row![body(marker).width(INDENT), body(title).font(SEMIBOLD)].align_y(Center))
            .padding([FIELD, GROUP])
            .style(action_style(None, PRIMARY))
            .on_press(toggle);
    // A new error must not shift the input subtree to a different child slot.
    let header = column![row![heading, Space::new().width(Fill), summary.into()].align_y(Center)]
        .spacing(FIELD)
        .push(problem.map(error));
    column![header].spacing(GROUP).push(content).into()
}

pub fn detail<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Container<'a, M> {
    container(content).padding(iced::Padding::ZERO.left(INDENT))
}

/// Same number of equally sized data columns for header and rows. Callers
/// format each column consistently (precision, units) before rendering.
pub fn table_row<'a, M: 'a, const N: usize>(
    name: impl Into<String>,
    values: [impl Into<String>; N],
    header: bool,
) -> Element<'a, M> {
    let name = if header { caption(name) } else { body(name) };
    let mut cells = row![name.width(Fill)].spacing(GROUP).align_y(Center);
    for value in values {
        let cell = if header {
            caption(value)
        } else {
            number(value)
        };
        cells = cells.push(cell.width(Fill).align_x(Right));
    }
    let line = container(cells).padding([if header { 6.0 } else { FIELD }, 0.0]);
    if header {
        column![line, separator()].into()
    } else {
        line.into()
    }
}
