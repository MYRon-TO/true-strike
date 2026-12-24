use iced::{
    Center, Element, Fill,
    widget::{Row, column, container, opaque, responsive, row, scrollable, stack},
};

use super::{
    MIN,
    Message::{self, *},
    ORDER,
    Panel::{self, *},
    RAIL, State,
    Visibility::*,
    divider::Divider,
};
use crate::gui::style::{
    self,
    controls::{self, Action, FIELD, GROUP},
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

fn action<'a>(label: &str, msg: Message) -> Element<'a, Message> {
    controls::action_button(label, Action::Secondary)
        .padding([FIELD, GROUP])
        .on_press(msg)
        .into()
}

impl State {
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
            entries = entries.push(action("恢复", Restore));
        }
        for panel in ORDER {
            let visible = self.visibility(panel);
            let overlay = self.overlay(panel).is_some();
            let symbol = if visible == Collapsed { "▸ " } else { "" };
            let suffix = if pending(panel) { " · 待处理" } else { "" };
            let label = format!("{symbol}{}{suffix}", panel.title());
            let message = self.dispatch(panel);
            let mut entry =
                row![controls::selectable(label, visible == Expanded).on_press(message)];
            if panel != Observation {
                entry = entry.push(if overlay {
                    action("平铺", OpenBase(panel))
                } else {
                    action("覆盖", OpenOverlay(panel))
                });
            }
            entries = entries.push(entry);
        }
        scrollable(entries)
            .horizontal()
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
                return fit(self.panel(panel, map, &body), width);
            }
            let mut base = Row::new().height(Fill);
            let mut has_base = false;
            for panel in self.base_panels() {
                if has_base {
                    let pair = self.split_before(panel);
                    base = base.push(Element::new(Divider { pair, width }).map(map));
                }
                let content = if self.overlay(panel).is_some() {
                    action(&format!("{} · 已覆盖", panel.title()), OpenOverlay(panel)).map(map)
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
            } else if width < self.minimum() {
                column![
                    style::warning("空间不足，可横向滚动、折叠面板或选择覆盖（观察仅支持平铺）"),
                    scrollable(base).horizontal().width(Fill).height(Fill)
                ]
                .into()
            } else {
                container(base).width(Fill).height(Fill).into()
            };

            let mut layers = stack![base];
            for &(panel, visibility) in &self.overlays {
                let w = if visibility == Collapsed {
                    RAIL
                } else {
                    width.min(480.0)
                };
                let frame = self.panel(panel, map, &body);
                let frame = if visibility == Collapsed {
                    frame
                } else {
                    fit(frame, w - 2.0)
                };
                let overlay = container(frame)
                    .padding(1)
                    .width(w)
                    .height(Fill)
                    .style(|_| container::Style {
                        border: iced::border::color(style::LINE_STRONG).width(1),
                        ..container::background(style::SURFACE)
                    });
                layers = layers.push(container(opaque(overlay)).align_right(Fill));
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
        let close = action("关闭", Close(panel));
        let title = style::section_title(panel.title());
        if self.visibility(panel) == Collapsed {
            let expand = if self.overlay(panel).is_some() {
                OpenOverlay(panel)
            } else {
                OpenBase(panel)
            };
            let rail: Element<'_, Message> = column![title, action("展开", expand), close]
                .spacing(GROUP)
                .align_x(Center)
                .width(Fill)
                .into();
            return rail.map(map);
        }
        let mut header = row![title.width(Fill)].align_y(Center);
        header = if self.maximized.is_some() {
            header.push(action("恢复", Restore))
        } else {
            header
                .push(action("折叠", Collapse(panel)))
                .push(action("最大化", Maximize(panel)))
        };
        let header: Element<'_, Message> = header.push(close).padding(FIELD).spacing(FIELD).into();
        container(column![header.map(map), controls::separator(), body(panel)])
            .width(Fill)
            .height(Fill)
            .style(|_| container::background(style::SURFACE))
            .into()
    }
}

fn fit<'a, M: 'a>(panel: Element<'a, M>, width: f32) -> Element<'a, M> {
    if width >= MIN {
        panel
    } else {
        scrollable(container(panel).width(MIN))
            .horizontal()
            .width(Fill)
            .height(Fill)
            .into()
    }
}
