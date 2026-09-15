//! ROI preview widgets: image frame, ROI outline, candidate overlays, and result banner.

use super::*;
use iced::advanced::{
    Clipboard, Layout, Shell as EventShell, Widget, layout, mouse, renderer, text, widget::Tree,
};
use iced::advanced::{Renderer as _, text::Renderer as _};
use iced::{Color, Event, Font, Pixels, Rectangle, Size, alignment, border};

pub(crate) fn shape_candidate_preview(
    candidate: &crate::app_controller::message::ShapeTemplateCandidate,
) -> Element<'static, Message> {
    let width = f64::from(candidate.preview.canonical_width);
    let height = f64::from(candidate.preview.canonical_height);
    let points = candidate
        .preview
        .edge_points
        .iter()
        .map(|point| NormalizedRect {
            x: candidate.search_roi.x + candidate.search_roi.width * f64::from(point.x) / width,
            y: candidate.search_roi.y + candidate.search_roi.height * f64::from(point.y) / height,
            width: 0.0,
            height: 0.0,
        })
        .collect();
    let bounds = NormalizedRect {
        x: candidate.search_roi.x
            + candidate.search_roi.width * f64::from(candidate.preview.bounds.min_x) / width,
        y: candidate.search_roi.y
            + candidate.search_roi.height * f64::from(candidate.preview.bounds.min_y) / height,
        width: candidate.search_roi.width
            * f64::from(candidate.preview.bounds.max_x - candidate.preview.bounds.min_x + 1)
            / width,
        height: candidate.search_roi.height
            * f64::from(candidate.preview.bounds.max_y - candidate.preview.bounds.min_y + 1)
            / height,
    };
    Element::new(RoiPreview {
        frame: frames::preview_frame_image(candidate.source_frame()),
        roi: Some((
            candidate
                .token()
                .stage_id()
                .cloned()
                .unwrap_or_else(|| StageId::new("shape_candidate").expect("static id")),
            candidate.search_roi.into(),
            true,
        )),
        temporary: None,
        candidate_points: Some(points),
        candidate_bounds: Some(bounds),
        editable: false,
        dragging: false,
        result: None,
    })
}

pub(crate) fn preview<'a>(
    frame: Option<PreviewImage>,
    roi: Option<(StageId, NormalizedRect, bool)>,
    temporary: Option<NormalizedRect>,
    editable: bool,
    dragging: bool,
    result: Option<result_views::ResultTone>,
) -> Element<'a, Message> {
    let Some(frame) = frame else {
        return container(style::muted("无可用帧"))
            .center(Length::Fill)
            .into();
    };
    Element::new(RoiPreview {
        frame,
        roi,
        temporary,
        candidate_points: None,
        candidate_bounds: None,
        editable,
        dragging,
        result,
    })
}

pub(crate) fn inspection_preview<'a>(
    presentation: &InspectionPresentation,
    handle: image::Handle,
) -> Element<'a, Message> {
    let input = inspection_render_input(presentation);
    let dimensions = input.frame_dimensions;
    let primitives = input.primitives;
    Element::new(InspectionPreview {
        frame: PreviewImage {
            handle,
            width: dimensions.width,
            height: dimensions.height,
        },
        primitives,
    })
}
struct InspectionPreview {
    frame: PreviewImage,
    primitives: Vec<VisualizationPrimitive>,
}

impl Widget<Message, iced::Theme, iced::Renderer> for InspectionPreview {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(260.0))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(260.0))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        iced::widget::image::draw(
            renderer,
            layout,
            &self.frame.handle,
            None,
            border::Radius::default(),
            iced::ContentFit::Contain,
            iced::widget::image::FilterMethod::Linear,
            iced::Rotation::default(),
            1.0,
            1.0,
        );
        let Some(image) = preview_geometry::image_bounds(layout.bounds(), self.frame.dimensions())
        else {
            return;
        };
        iced::advanced::Renderer::start_layer(renderer, layout.bounds());
        for primitive in &self.primitives {
            let color = semantic_color(primitive.semantic);
            match &primitive.geometry {
                VisualizationGeometry::PixelRect(rect) => draw_outline(
                    renderer,
                    preview_geometry::frame_pixel_rect_to_display(
                        (
                            rect.x().get(),
                            rect.y().get(),
                            rect.width().get(),
                            rect.height().get(),
                        ),
                        self.frame.dimensions(),
                        image,
                    ),
                    color,
                ),
                VisualizationGeometry::PixelPointSet(points) => {
                    for point in points.points() {
                        let point = preview_geometry::frame_pixel_to_display(
                            (point.x().get(), point.y().get()),
                            self.frame.dimensions(),
                            image,
                        );
                        let size = semantic_point_size(primitive.semantic);
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: Rectangle::new(
                                    Point::new(point.x - size / 2.0, point.y - size / 2.0),
                                    Size::new(size, size),
                                ),
                                ..renderer::Quad::default()
                            },
                            color,
                        );
                    }
                }
            }
        }
        iced::advanced::Renderer::end_layer(renderer);
    }
}

struct RoiPreview {
    frame: PreviewImage,
    roi: Option<(StageId, NormalizedRect, bool)>,
    temporary: Option<NormalizedRect>,
    candidate_points: Option<Vec<NormalizedRect>>,
    candidate_bounds: Option<NormalizedRect>,
    editable: bool,
    dragging: bool,
    result: Option<result_views::ResultTone>,
}

impl Widget<Message, iced::Theme, iced::Renderer> for RoiPreview {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut EventShell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Some(image) = preview_geometry::image_bounds(layout.bounds(), self.frame.dimensions())
        else {
            return;
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if self.editable => {
                if let Some(point) = cursor
                    .position()
                    .and_then(|point| preview_geometry::display_to_normalized(point, image))
                {
                    shell.publish(Message::RoiPressed(point));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if self.dragging => {
                shell.publish(Message::RoiMoved(preview_geometry::clamp_to_normalized(
                    *position, image,
                )));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if self.dragging => {
                let point = cursor
                    .position()
                    .map(|point| preview_geometry::clamp_to_normalized(point, image));
                shell.publish(Message::RoiReleased(point));
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.editable && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        iced::widget::image::draw(
            renderer,
            layout,
            &self.frame.handle,
            None,
            border::Radius::default(),
            iced::ContentFit::Contain,
            iced::widget::image::FilterMethod::Linear,
            iced::Rotation::default(),
            1.0,
            1.0,
        );
        let Some(image) = preview_geometry::image_bounds(layout.bounds(), self.frame.dimensions())
        else {
            return;
        };
        // WGPU batches quads before images inside one layer. A separate layer is
        // required so ROI geometry is composited above the preview image.
        iced::advanced::Renderer::start_layer(renderer, layout.bounds());
        if let Some((stage_id, roi, enabled)) = &self.roi {
            let color = if *enabled {
                Color::from_rgb8(0, 220, 90)
            } else {
                Color::from_rgba8(180, 180, 180, 0.65)
            };
            let bounds = preview_geometry::normalized_to_display(*roi, image);
            draw_outline(renderer, bounds, color);
            draw_label(
                renderer,
                stage_id.as_str(),
                Point::new(bounds.x + 3.0, bounds.y + 2.0),
                image.width,
                color,
                *viewport,
            );
        }
        if let Some(temporary) = self.temporary {
            draw_outline(
                renderer,
                preview_geometry::normalized_to_display(temporary, image),
                Color::from_rgb8(255, 190, 0),
            );
        }
        if let Some(bounds) = self.candidate_bounds {
            draw_outline(
                renderer,
                preview_geometry::normalized_to_display(bounds, image),
                Color::from_rgb8(255, 80, 220),
            );
        }
        if let Some(points) = &self.candidate_points {
            use iced::advanced::Renderer as _;
            for point in points {
                let position = preview_geometry::normalized_to_display(*point, image);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: position.x - 1.5,
                            y: position.y - 1.5,
                            width: 3.0,
                            height: 3.0,
                        },
                        ..renderer::Quad::default()
                    },
                    Color::from_rgb8(0, 210, 255),
                );
            }
        }
        if let Some(tone) = self.result {
            draw_result_banner(renderer, image, tone, *viewport);
        }
        iced::advanced::Renderer::end_layer(renderer);
    }
}

fn draw_outline(renderer: &mut iced::Renderer, bounds: Rectangle, color: Color) {
    use iced::advanced::Renderer as _;

    for (width, border_color) in [(5.0, Color::WHITE), (2.0, color)] {
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: iced::Border {
                    color: border_color,
                    width,
                    radius: border::Radius::default(),
                },
                snap: true,
                ..renderer::Quad::default()
            },
            Color::TRANSPARENT,
        );
    }
}

fn draw_label(
    renderer: &mut iced::Renderer,
    label: &str,
    position: Point,
    max_width: f32,
    color: Color,
    viewport: Rectangle,
) {
    let label_text = || text::Text {
        content: label.to_owned(),
        bounds: Size::new(max_width, 20.0),
        size: Pixels(14.0),
        line_height: text::LineHeight::default(),
        font: Font::DEFAULT,
        align_x: text::Alignment::Left,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    };
    for offset in [
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
        (-1.0, 0.0),
        (1.0, 0.0),
        (-1.0, 1.0),
        (0.0, 1.0),
        (1.0, 1.0),
    ] {
        renderer.fill_text(
            label_text(),
            Point::new(position.x + offset.0, position.y + offset.1),
            Color::WHITE,
            viewport,
        );
    }
    renderer.fill_text(label_text(), position, color, viewport);
}

fn draw_result_banner(
    renderer: &mut iced::Renderer,
    image: Rectangle,
    tone: result_views::ResultTone,
    viewport: Rectangle,
) {
    // The banner covers live camera pixels, so it keeps the strong result color as
    // its surface and separates itself from the frame with a light border.
    use iced::advanced::Renderer as _;

    let width = (image.width * 0.72).clamp(220.0, 520.0).min(image.width);
    let height = (image.height * 0.24).clamp(72.0, 120.0).min(image.height);
    let bounds = Rectangle {
        x: image.center_x() - width / 2.0,
        y: image.center_y() - height / 2.0,
        width,
        height,
    };
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: iced::Border {
                color: style::SURFACE,
                width: 4.0,
                radius: 8.0.into(),
            },
            snap: true,
            ..renderer::Quad::default()
        },
        tone.mark(),
    );
    renderer.fill_text(
        text::Text {
            content: tone.label().to_owned(),
            bounds: bounds.size(),
            size: Pixels((height * 0.48).clamp(34.0, 58.0)),
            line_height: text::LineHeight::default(),
            font: Font::DEFAULT,
            align_x: text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        },
        Point::new(bounds.center_x(), bounds.center_y()),
        style::SURFACE,
        viewport,
    );
}
