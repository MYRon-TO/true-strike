use iced::{
    Center, Element, Fill,
    widget::{Row, column, container, responsive, row, scrollable, stack},
};

use super::{
    MIN,
    Message::{self, *},
    ORDER,
    Panel::{self, *},
    State,
    Visibility::*,
    divider::Divider,
    hover::Watch,
    shield::shield,
};
use crate::gui::style::{
    self,
    controls::{self, Badge, FIELD, GROUP, Icon, badge, icon_button},
};

impl Panel {
    pub fn title(self) -> &'static str {
        match self {
            Feedback => "反馈",
            Observation => "观察",
            Channels => "通道",
            Stages => "阶段",
            Decision => "判定",
        }
    }
}

impl State {
    pub(super) fn dispatch(&self, panel: Panel) -> Message {
        match self.visibility(panel) {
            Hidden => OpenBase(panel),
            Expanded | Collapsed => Close(panel),
        }
    }

    /// Place in the navigation bar, outside the maximizable operation layer.
    pub fn dispatcher<'a>(&self, pending: impl Fn(Panel) -> bool) -> Element<'a, Message> {
        let mut entries = Row::new().spacing(GROUP);
        if self.maximized.is_some() {
            entries = entries.push(icon_button(Icon::Restore, "恢复布局", Some(Restore)));
        }
        for panel in ORDER {
            let visible = self.visibility(panel);
            let mut label = row![style::body(panel.title())]
                .spacing(FIELD)
                .align_y(Center);
            if visible == Collapsed {
                label = label.push(badge("折叠", Badge::Neutral));
            }
            if pending(panel) {
                label = label.push(badge("待处理", Badge::Pending));
            }
            entries = entries.push(
                controls::selectable_row(label, visible != Hidden).on_press(self.dispatch(panel)),
            );
        }
        // Keep the scrollbar in the spare eight pixels, clear of button targets.
        scrollable(entries)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new()
                    .width(GROUP)
                    .scroller_width(GROUP),
            ))
            .width(Fill)
            .height(controls::BAR_HEIGHT)
            .into()
    }

    /// Provide fresh body elements for the available space; body messages pass
    /// through unchanged. Only the layout chrome uses `map`.
    pub fn operation<'a, M: 'a>(
        &'a self,
        map: impl Fn(Message) -> M + Copy + 'a,
        body: impl Fn(Panel) -> Element<'a, M> + 'a,
    ) -> Element<'a, M> {
        responsive(move |size| {
            let width = size.width;
            if let Some(panel) = self.maximized {
                return viewport(self.panel(panel, map, &body), width.max(MIN), None, None);
            }
            let mut base = Row::new().height(Fill);
            let mut has_base = false;
            for panel in self.base_panels() {
                if has_base {
                    let pair = self.split_before(panel);
                    base = base.push(
                        Element::new(Divider {
                            pair,
                            width,
                            scrollable: width < self.minimum(),
                        })
                        .map(map),
                    );
                }
                let content = if self.visibility(panel) == Collapsed {
                    rail(panel).map(map)
                } else {
                    self.panel(panel, map, &body)
                };
                base = base.push(
                    container(content)
                        .width(self.base_width(panel, width))
                        .height(Fill)
                        .clip(true),
                );
                has_base = true;
            }
            if !has_base {
                return container(style::muted("从调度中心打开面板"))
                    .center(Fill)
                    .into();
            }
            let warning = (width < self.minimum())
                .then(|| style::warning("空间不足，可横向滚动、折叠或关闭面板").into());
            let content = stack![base, Element::new(Watch::Rails(self)).map(map)];
            let popup = self.peek.map(|(panel, rect)| {
                let frame = viewport(
                    self.panel(panel, map, &body),
                    (rect.width - 2.).max(MIN),
                    None,
                    None,
                );
                let frame = container(frame)
                    .padding(1)
                    .width(Fill)
                    .height(Fill)
                    .style(|_| container::Style {
                        border: iced::border::color(style::LINE_STRONG).width(1),
                        ..container::background(style::SURFACE)
                    });
                positioned(frame.into(), rect, map)
            });
            viewport(content.into(), width.max(self.minimum()), warning, popup)
        })
        .into()
    }

    fn panel<'a, M: 'a>(
        &self,
        panel: Panel,
        map: impl Fn(Message) -> M + Copy + 'a,
        body: &impl Fn(Panel) -> Element<'a, M>,
    ) -> Element<'a, M> {
        let close = icon_button(Icon::Close, "关闭面板", Some(Close(panel)));
        let mut header = row![style::section_title(panel.title()).width(Fill)].align_y(Center);
        header = if self.maximized.is_some() {
            header.push(icon_button(Icon::Restore, "恢复布局", Some(Restore)))
        } else if self.visibility(panel) == Collapsed {
            header.push(icon_button(Icon::Expand, "原地展开", Some(OpenBase(panel))))
        } else {
            header
                .push(icon_button(
                    Icon::Collapse,
                    "折叠面板",
                    Some(Collapse(panel)),
                ))
                .push(icon_button(
                    Icon::Maximize,
                    "最大化面板",
                    Some(Maximize(panel)),
                ))
        };
        let header: Element<'_, Message> = header.push(close).padding(FIELD).spacing(FIELD).into();
        container(column![header.map(map), controls::separator(), body(panel)])
            .width(Fill)
            .height(Fill)
            .style(|_| container::background(style::SURFACE))
            .into()
    }
}

pub(super) fn positioned<'a, M: 'a, R: iced::advanced::renderer::Renderer + 'a>(
    frame: Element<'a, M, iced::Theme, R>,
    rect: iced::Rectangle,
    map: impl Fn(Message) -> M + 'a,
) -> Element<'a, M, iced::Theme, R> {
    let front = stack![shield(frame, Fill), Element::new(Watch::Popup).map(map)]
        .width(rect.width)
        .height(rect.height);
    container(front)
        .padding(iced::Padding::ZERO.left(rect.x).top(rect.y))
        .into()
}

fn rail<'a>(panel: Panel) -> Element<'a, Message> {
    column![
        style::section_title(panel.title()),
        icon_button(Icon::Expand, "原地展开", Some(OpenBase(panel))),
        icon_button(Icon::Close, "关闭面板", Some(Close(panel)))
    ]
    .spacing(GROUP)
    .align_x(Center)
    .width(Fill)
    .into()
}

// Keep the scrollable at the same child index even when the warning disappears.
// Horizontal scrolling removes the width limit, so bound any Fill children here.
pub(super) fn viewport<'a, M: 'a, R: iced::advanced::text::Renderer + 'a>(
    content: Element<'a, M, iced::Theme, R>,
    content_width: f32,
    warning: Option<Element<'a, M, iced::Theme, R>>,
    popup: Option<Element<'a, M, iced::Theme, R>>,
) -> Element<'a, M, iced::Theme, R> {
    column![
        column(warning),
        stack![
            scrollable(container(content).width(content_width).height(Fill))
                .horizontal()
                .width(Fill)
                .height(Fill)
        ]
        .extend(popup)
    ]
    .into()
}
