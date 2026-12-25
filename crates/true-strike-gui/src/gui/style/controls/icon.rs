//! Small line icons drawn in the button's foreground color, without a symbol font.
use super::*;
use iced::{
    Rectangle, Size,
    advanced::{Layout, Widget, layout, mouse, renderer, widget::Tree},
    widget::tooltip,
};

pub enum Icon {
    Up,
    Down,
    Close,
    Collapse,
    Expand,
    Maximize,
    Restore,
}

pub fn icon_button<'a, M: Clone + 'a>(
    icon: Icon,
    hint: &str,
    message: Option<M>,
) -> Element<'a, M> {
    sized_icon_button(icon, hint, message, 32.0)
}

pub fn sized_icon_button<'a, M: Clone + 'a>(
    icon: Icon,
    hint: &str,
    message: Option<M>,
    size: f32,
) -> Element<'a, M> {
    let size = size.max(32.0);
    tooltip(
        button(Element::new(icon))
            .padding(0)
            .width(size)
            .height(size)
            .style(action_style(None, PRIMARY))
            .on_press_maybe(message),
        caption(hint),
        tooltip::Position::Top,
    )
    .style(panel_style)
    .into()
}

impl<M, R: renderer::Renderer> Widget<M, Theme, R> for Icon {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &R, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut R,
        _: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let center = layout.bounds().center();
        let mut stroke = |x: i32, y: i32, w: f32, h: f32| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: center.x + x as f32,
                        y: center.y + y as f32,
                        width: w,
                        height: h,
                    },
                    ..Default::default()
                },
                style.text_color,
            );
        };
        match self {
            Self::Up | Self::Down => {
                let direction = if matches!(self, Self::Up) { 1 } else { -1 };
                stroke(-1, -7, 2., 14.);
                for i in 0..=6 {
                    let y = direction * (i - 7) - 1;
                    stroke(i - 1, y, 2., 2.);
                    stroke(-i - 1, y, 2., 2.);
                }
            }
            Self::Close => {
                for i in -6..=6 {
                    stroke(i - 1, i - 1, 2., 2.);
                    stroke(i - 1, -i - 1, 2., 2.);
                }
            }
            Self::Collapse | Self::Expand => {
                stroke(-7, -1, 14., 2.);
                if matches!(self, Self::Expand) {
                    stroke(-1, -7, 2., 14.);
                }
            }
            Self::Maximize | Self::Restore => {
                let restore = matches!(self, Self::Restore);
                let side = if restore { 10 } else { 14 };
                stroke(-7, 7 - side, side as f32, 2.);
                stroke(-7, 5, side as f32, 2.);
                stroke(-7, 7 - side, 2., side as f32);
                stroke(side - 9, 7 - side, 2., side as f32);
                if restore {
                    stroke(-3, -7, 10., 2.);
                    stroke(5, -7, 2., 10.);
                    stroke(-3, -5, 2., 2.);
                    stroke(3, 1, 2., 2.);
                }
            }
        }
    }
}
