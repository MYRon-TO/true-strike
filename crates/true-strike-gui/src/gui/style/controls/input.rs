use super::*;
use iced::{
    Event, Rectangle, Renderer, Size,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer, text as advanced_text,
        widget::{Operation, Tree, tree},
    },
    widget::TextInput,
};

/// Accept an already wired input so callers keep their id, submit and paste
/// handlers. The ring reads iced's actual focus, not a copy in the view model.
pub fn field<'a, M: Clone + 'a>(
    name: impl Into<String>,
    input: TextInput<'a, M>,
    problem: Option<&str>,
) -> Element<'a, M> {
    let input = input
        .size(16)
        .line_height(text::LineHeight::Absolute(Pixels(24.0)))
        .padding([FIELD, GROUP])
        .style(|theme, status| {
            if status == text_input::Status::Disabled {
                return disabled_input_style(theme, status);
            }
            text_input::Style {
                background: if status == text_input::Status::Hovered {
                    PAGE
                } else {
                    SURFACE
                }
                .into(),
                border: Border {
                    color: LINE_STRONG,
                    width: 1.0,
                    radius: CONTROL_RADIUS.into(),
                },
                value: TEXT,
                ..disabled_input_style(theme, status)
            }
        });
    // The reserved 4 px also provide the label/error spacing, even unfocused.
    let control = Element::new(FocusRing(container(input).padding(FIELD)));
    iced::widget::column![caption(name), control]
        .push(problem.map(error))
        .into()
}

// iced's Container is transparent to the child state tree. Forward all input
// behavior, adding only the outer stroke (a text_input::Style border is inset).
struct FocusRing<'a, M>(Container<'a, M>);

impl<M: Clone> Widget<M, Theme, Renderer> for FocusRing<'_, M> {
    fn tag(&self) -> tree::Tag {
        self.0.tag()
    }
    fn state(&self) -> tree::State {
        self.0.state()
    }
    fn diff(&self, tree: &mut Tree) {
        self.0.diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.0.size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0.layout(tree, renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.0.operate(tree, layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.0.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.0
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        type InputState = text_input::State<<Renderer as advanced_text::Renderer>::Paragraph>;
        if tree.state.downcast_ref::<InputState>().is_focused() {
            container::draw_background(
                renderer,
                &container::Style {
                    border: Border {
                        color: FOCUS,
                        width: 2.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                },
                layout.bounds(),
            );
        }
        self.0
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}
