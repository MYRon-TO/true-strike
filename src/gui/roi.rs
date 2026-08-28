//! ROI preview drawing, pointer gestures, and GUI-local selection state.

use super::*;
use crate::scheme::NormalizedRoi;
use iced::advanced::{
    Clipboard, Layout, Shell as EventShell, Widget, layout, mouse, renderer, text, widget::Tree,
};
use iced::advanced::{Renderer as _, text::Renderer as _};
use iced::{Color, Event, Font, Pixels, Point, Rectangle, Size, alignment, border};

use super::preview_geometry::{self, NormalizedRect};
use crate::inspection::result::{
    Visualization, VisualizationGeometry, VisualizationPrimitive, VisualizationSemantic,
};

#[derive(Clone, Debug, PartialEq)]
pub enum LocalShapeRoiSource {
    NewStage { source_draft_version: u64 },
    ExistingStage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum RoiSelection {
    #[default]
    Idle,
    Dragging {
        mode_session_id: crate::domain::id::ModeSessionId,
        stage_id: StageId,
        start: Point,
        current: Point,
        local_shape_source: Option<LocalShapeRoiSource>,
    },
    /// GUI-local search ROI for shape extraction. It is deliberately not a draft mutation.
    LocalShapePending {
        mode_session_id: crate::domain::id::ModeSessionId,
        stage_id: StageId,
        pending_roi: NormalizedRect,
        preview_size: Option<(u32, u32)>,
        source: LocalShapeRoiSource,
    },
    Submitting {
        mode_session_id: crate::domain::id::ModeSessionId,
        stage_id: StageId,
        pending_roi: NormalizedRect,
    },
}

impl RoiSelection {
    pub fn temporary_rect(&self) -> Option<NormalizedRect> {
        match self {
            Self::Dragging { start, current, .. } => preview_geometry::drag_rect(*start, *current),
            Self::LocalShapePending { pending_roi, .. } | Self::Submitting { pending_roi, .. } => {
                Some(*pending_roi)
            }
            Self::Idle => None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        matches!(self, Self::Dragging { .. })
    }

    pub fn cancel(&mut self) {
        *self = Self::Idle;
    }
}

pub fn authoritative_edit_roi(
    screen: &EditScreenSnapshot,
    selected: Option<&StageId>,
) -> Option<(StageId, NormalizedRect, bool)> {
    let selected = selected?;
    let stage = screen
        .draft
        .stages
        .iter()
        .find(|stage| &stage.stage_id == selected)?;
    let roi = match stage.operator_id.as_str() {
        form::COLOR_MEAN_MATCH_OPERATOR_ID => {
            crate::scheme::operators::color_mean_match::parse_validated(&stage.parameters).roi
        }
        shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID => {
            crate::scheme::operators::shape_template_match::parse_validated_search_roi(
                &stage.parameters,
            )
        }
        _ => return None,
    };
    Some((stage.stage_id.clone(), roi.into(), stage.enabled))
}

pub fn authoritative_production_roi(
    screen: &crate::app_controller::snapshot::ProductionScreenSnapshot,
    selected: Option<&StageId>,
) -> Option<(StageId, NormalizedRect, bool)> {
    let selected = selected?;
    let stage = screen
        .stages
        .iter()
        .find(|stage| &stage.stage_id == selected && stage.enabled)?;
    let roi = match &stage.visualization {
        crate::app_controller::snapshot::ProductionStageVisualization::ColorRoi(roi)
        | crate::app_controller::snapshot::ProductionStageVisualization::ShapeSearchRoi(roi) => {
            *roi
        }
        crate::app_controller::snapshot::ProductionStageVisualization::None => return None,
    };
    Some((stage.stage_id.clone(), roi.into(), true))
}

impl From<NormalizedRoi> for NormalizedRect {
    fn from(value: NormalizedRoi) -> Self {
        Self {
            x: value.x,
            y: value.y,
            width: value.width,
            height: value.height,
        }
    }
}

pub fn shape_candidate_preview(
    candidate: &crate::app_controller::message::ShapeTemplateCandidate,
) -> Element<'static, Message> {
    let width = f64::from(candidate.template.canonical_width());
    let height = f64::from(candidate.template.canonical_height());
    let points = candidate
        .template
        .edge_points()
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
            + candidate.search_roi.width * f64::from(candidate.template_bounds.min_x) / width,
        y: candidate.search_roi.y
            + candidate.search_roi.height * f64::from(candidate.template_bounds.min_y) / height,
        width: candidate.search_roi.width
            * f64::from(candidate.template_bounds.max_x - candidate.template_bounds.min_x + 1)
            / width,
        height: candidate.search_roi.height
            * f64::from(candidate.template_bounds.max_y - candidate.template_bounds.min_y + 1)
            / height,
    };
    Element::new(RoiPreview {
        frame: frames::preview_frame_image(&candidate.source_frame),
        roi: Some((
            candidate
                .optional_source_stage_id
                .clone()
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

pub fn preview<'a>(
    frame: Option<PreviewImage>,
    roi: Option<(StageId, NormalizedRect, bool)>,
    temporary: Option<NormalizedRect>,
    editable: bool,
    dragging: bool,
    result: Option<result_views::ResultTone>,
) -> Element<'a, Message> {
    let Some(frame) = frame else {
        return container(text("无可用帧")).center(Length::Fill).into();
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

pub fn inspection_preview<'a>(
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

#[derive(Debug, PartialEq)]
pub(super) struct InspectionRenderInput {
    pub frame_dimensions: Size<u32>,
    pub primitives: Vec<VisualizationPrimitive>,
}

pub(super) fn inspection_render_input(
    presentation: &InspectionPresentation,
) -> InspectionRenderInput {
    let image = presentation.frame().image();
    let primitives = match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match &output.visualization {
            Visualization::None => Vec::new(),
            Visualization::Primitives(primitives) => ordered_inspection_primitives(
                primitives,
                &output
                    .stage_outputs
                    .iter()
                    .map(|output| output.stage_id.clone())
                    .collect::<Vec<_>>(),
            ),
        },
        InspectionPresentationOutcome::Failed(_) => Vec::new(),
    };
    InspectionRenderInput {
        frame_dimensions: Size::new(image.width().get(), image.height().get()),
        primitives,
    }
}

pub(super) fn ordered_inspection_primitives(
    primitives: &[VisualizationPrimitive],
    stages: &[StageId],
) -> Vec<VisualizationPrimitive> {
    let mut ordered = primitives.to_vec();
    ordered.sort_by_key(|primitive| {
        let stage = stages
            .iter()
            .position(|stage| stage == &primitive.source_stage_id)
            .expect("visualization primitive is missing its ordered stage output");
        (stage, semantic_order(primitive.semantic))
    });
    ordered
}

const fn semantic_order(semantic: VisualizationSemantic) -> u8 {
    match semantic {
        VisualizationSemantic::SearchRegion => 0,
        VisualizationSemantic::ExpectedTemplate => 1,
        VisualizationSemantic::BestMatch => 2,
        VisualizationSemantic::MissingTemplate => 3,
    }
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

const fn semantic_color(semantic: VisualizationSemantic) -> Color {
    match semantic {
        VisualizationSemantic::SearchRegion => Color::from_rgb(1.0, 0.75, 0.0),
        VisualizationSemantic::ExpectedTemplate => Color::from_rgb(0.0, 0.75, 1.0),
        VisualizationSemantic::BestMatch => Color::from_rgb(0.0, 0.9, 0.25),
        VisualizationSemantic::MissingTemplate => Color::from_rgb(1.0, 0.1, 0.2),
    }
}

const fn semantic_point_size(semantic: VisualizationSemantic) -> f32 {
    match semantic {
        VisualizationSemantic::SearchRegion => 2.0,
        VisualizationSemantic::ExpectedTemplate => 3.0,
        VisualizationSemantic::BestMatch => 4.0,
        VisualizationSemantic::MissingTemplate => 5.0,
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
                color: Color::WHITE,
                width: 4.0,
                radius: 8.0.into(),
            },
            snap: true,
            ..renderer::Quad::default()
        },
        tone.background(),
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
        Color::WHITE,
        viewport,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspection_semantics_have_stable_layer_style() {
        let semantics = [
            VisualizationSemantic::SearchRegion,
            VisualizationSemantic::ExpectedTemplate,
            VisualizationSemantic::BestMatch,
            VisualizationSemantic::MissingTemplate,
        ];
        assert_eq!(semantics.map(semantic_order), [0, 1, 2, 3]);
        assert_eq!(semantics.map(semantic_point_size), [2.0, 3.0, 4.0, 5.0]);
        let colors = semantics.map(semantic_color);
        for left in 0..colors.len() {
            for right in left + 1..colors.len() {
                assert_ne!(colors[left], colors[right]);
            }
        }
    }

    fn primitive(stage: &str, semantic: VisualizationSemantic) -> VisualizationPrimitive {
        VisualizationPrimitive {
            source_stage_id: StageId::new(stage).unwrap(),
            semantic,
            geometry: VisualizationGeometry::PixelPointSet(
                crate::inspection::result::PixelPointSet::new(vec![]).unwrap(),
            ),
        }
    }

    #[test]
    fn inspection_primitives_sort_by_core_stage_then_semantic() {
        let stages = vec![
            StageId::new("second").unwrap(),
            StageId::new("first").unwrap(),
        ];
        let input = vec![
            primitive("first", VisualizationSemantic::MissingTemplate),
            primitive("second", VisualizationSemantic::BestMatch),
            primitive("first", VisualizationSemantic::SearchRegion),
            primitive("second", VisualizationSemantic::ExpectedTemplate),
        ];
        let ordered = ordered_inspection_primitives(&input, &stages);
        assert_eq!(
            ordered
                .iter()
                .map(|item| (item.source_stage_id.as_str(), item.semantic))
                .collect::<Vec<_>>(),
            vec![
                ("second", VisualizationSemantic::ExpectedTemplate),
                ("second", VisualizationSemantic::BestMatch),
                ("first", VisualizationSemantic::SearchRegion),
                ("first", VisualizationSemantic::MissingTemplate),
            ]
        );
    }
}
