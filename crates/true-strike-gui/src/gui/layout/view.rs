use iced::{
    Center, Element, Fill,
    widget::{Row, column, container, responsive, row, scrollable, stack},
};

use super::{
    Message::{self, *},
    ORDER,
    Panel::{self, *},
    State,
    Visibility::*,
    divider::Divider,
    shield::shield,
};
use crate::gui::style::{
    self,
    controls::{self, Action, FIELD, GROUP, Icon},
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
    fn icon<'a>(&self, icon: Icon, hint: &str, msg: Message) -> Element<'a, Message> {
        controls::sized_icon_button(icon, hint, Some(msg), if self.touch { 44. } else { 32. })
    }
    fn action<'a>(&self, label: &str, msg: Message) -> Element<'a, Message> {
        let padding = if self.touch {
            controls::TOUCH_PADDING
        } else {
            [FIELD, GROUP]
        };
        controls::action_button(label, Action::Secondary)
            .padding(padding)
            .on_press(msg)
            .into()
    }

    pub(super) fn dispatch(&self, panel: Panel) -> Message {
        if self.overlay(panel).is_some() {
            OpenOverlay(panel)
        } else if self.visibility(panel) == Expanded {
            Collapse(panel)
        } else {
            OpenBase(panel)
        }
    }

    /// Place in the navigation bar, outside the maximizable operation layer.
    pub fn dispatcher<'a>(&self, pending: impl Fn(Panel) -> bool) -> Element<'a, Message> {
        let mut entries = Row::new().spacing(GROUP);
        if self.maximized.is_some() {
            entries = entries.push(self.icon(Icon::Restore, "恢复布局", Restore));
        }
        for panel in ORDER {
            let visible = self.visibility(panel);
            let overlay = self.overlay(panel).is_some();
            let symbol = if visible == Collapsed { "▸ " } else { "" };
            let suffix = if pending(panel) { " · 待处理" } else { "" };
            let label = format!("{symbol}{}{suffix}", panel.title());
            let message = self.dispatch(panel);
            let mut entry = row![
                controls::selectable(label, visible == Expanded)
                    .padding([(self.target() - 32.0) / 2.0, 0.0])
                    .on_press(message)
            ];
            if panel != Observation {
                entry = entry.push(if overlay {
                    self.action("平铺", OpenBase(panel))
                } else {
                    self.action("覆盖", OpenOverlay(panel))
                });
            }
            entries = entries.push(entry);
        }
        // Keep the scrollbar in the spare eight pixels, clear of button targets.
        scrollable(entries)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new()
                    .width(GROUP)
                    .scroller_width(GROUP),
            ))
            .width(Fill)
            .height(controls::BAR_HEIGHT + self.target() - 32.0)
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
                return self.fit(self.panel(panel, map, &body), width);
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
                            grip: self.target(),
                            scrollable: width < self.minimum(),
                        })
                        .map(map),
                    );
                }
                let content = if self.overlay(panel).is_some() {
                    self.action(&format!("{} · 已覆盖", panel.title()), OpenOverlay(panel))
                        .map(map)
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
            let base: Element<'_, M> = if !has_base {
                container(style::muted("从调度中心打开面板"))
                    .center(Fill)
                    .into()
            } else {
                let warning = (width < self.minimum()).then(|| {
                    style::warning("空间不足，可横向滚动、折叠面板或选择覆盖（观察仅支持平铺）")
                        .into()
                });
                viewport(base.into(), width.max(self.minimum()), warning)
            };

            let mut layers = stack![base];
            for &(panel, visibility) in &self.overlays {
                let w = if visibility == Collapsed {
                    self.rail()
                } else {
                    width.min(480.0)
                };
                let frame = self.panel(panel, map, &body);
                let frame = if visibility == Collapsed {
                    frame
                } else {
                    self.fit(frame, w - 2.0)
                };
                let overlay = container(frame)
                    .padding(1)
                    .width(w)
                    .height(Fill)
                    .style(|_| container::Style {
                        border: iced::border::color(style::LINE_STRONG).width(1),
                        ..container::background(style::SURFACE)
                    });
                layers = layers.push(container(shield(overlay, w)).align_right(Fill));
            }
            layers.into()
        })
        .into()
    }

    fn panel<'a, M: 'a>(
        &self,
        panel: Panel,
        map: impl Fn(Message) -> M + Copy + 'a,
        body: &impl Fn(Panel) -> Element<'a, M>,
    ) -> Element<'a, M> {
        let close = self.icon(Icon::Close, "关闭面板", Close(panel));
        let title = style::section_title(panel.title());
        if self.visibility(panel) == Collapsed {
            let expand = if self.overlay(panel).is_some() {
                OpenOverlay(panel)
            } else {
                OpenBase(panel)
            };
            let rail: Element<'_, Message> =
                column![title, self.icon(Icon::Expand, "展开面板", expand), close]
                    .spacing(GROUP)
                    .align_x(Center)
                    .width(Fill)
                    .into();
            return rail.map(map);
        }
        let mut header = row![title.width(Fill)].align_y(Center);
        header = if self.maximized.is_some() {
            header.push(self.icon(Icon::Restore, "恢复布局", Restore))
        } else {
            header
                .push(self.icon(Icon::Collapse, "折叠面板", Collapse(panel)))
                .push(self.icon(Icon::Maximize, "最大化面板", Maximize(panel)))
        };
        let header: Element<'_, Message> = header.push(close).padding(FIELD).spacing(FIELD).into();
        container(column![header.map(map), controls::separator(), body(panel)])
            .width(Fill)
            .height(Fill)
            .style(|_| container::background(style::SURFACE))
            .into()
    }

    fn fit<'a, M: 'a>(&self, panel: Element<'a, M>, width: f32) -> Element<'a, M> {
        viewport(panel, width.max(self.panel_min()), None)
    }
}

// Keep the scrollable at the same child index even when the warning disappears.
// Horizontal scrolling removes the width limit, so bound any Fill children here.
pub(super) fn viewport<'a, M: 'a, R: iced::advanced::text::Renderer + 'a>(
    content: Element<'a, M, iced::Theme, R>,
    content_width: f32,
    warning: Option<Element<'a, M, iced::Theme, R>>,
) -> Element<'a, M, iced::Theme, R> {
    column![
        column(warning),
        scrollable(container(content).width(content_width).height(Fill))
            .horizontal()
            .width(Fill)
            .height(Fill)
    ]
    .into()
}
