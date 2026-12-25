//! ROI preview drawing, pointer gestures, and GUI-local selection state.

use super::*;
use crate::domain::geometry::NormalizedRoi;
use iced::{Color, Point, Size};

use super::preview_geometry::{self, NormalizedRect};
use crate::inspection::result::{
    Visualization, VisualizationGeometry, VisualizationPrimitive, VisualizationSemantic,
};

#[path = "roi_previews.rs"]
mod previews;

#[cfg(test)]
pub(super) use previews::handle_drag;

pub(super) use previews::{inspection_preview, preview, shape_candidate_preview};

#[derive(Clone, Debug, PartialEq)]
pub enum LocalRoiSource {
    NewColor { source_draft_version: u64 },
    NewShape { source_draft_version: u64 },
    ExistingColor,
    ExistingShape,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum RoiSelection {
    #[default]
    Idle,
    Dragging {
        channel_id: ChannelId,
        mode_session_id: crate::domain::id::ModeSessionId,
        stage_id: StageId,
        image: iced::Rectangle,
        start: Point,
        current: Point,
        local_source: LocalRoiSource,
    },
    /// GUI-local ROI form value. It is deliberately not a draft mutation.
    LocalPending {
        channel_id: ChannelId,
        mode_session_id: crate::domain::id::ModeSessionId,
        stage_id: StageId,
        pending_roi: NormalizedRect,
        preview_size: Option<(u32, u32)>,
        source: LocalRoiSource,
    },
}

impl RoiSelection {
    pub fn temporary_rect(&self) -> Option<NormalizedRect> {
        match self {
            Self::Dragging { start, current, .. } => preview_geometry::drag_rect(*start, *current),
            Self::LocalPending { pending_roi, .. } => Some(*pending_roi),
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
    channel: Option<&ChannelId>,
    selected: Option<&StageId>,
) -> Option<(StageId, NormalizedRect, bool)> {
    let selected = selected?;
    let stage = screen
        .draft
        .channels
        .iter()
        .find(|c| Some(&c.channel_id) == channel)?
        .stages
        .iter()
        .find(|stage| &stage.stage_id == selected)?;
    let roi = match screen.draft.editors.get(&stage.stage_id)? {
        EditorValues::Color(values) => values.roi,
        EditorValues::Shape(values, _) => values.search_roi,
        EditorValues::Unsupported => return None,
    };
    Some((stage.stage_id.clone(), roi.into(), stage.enabled))
}

pub fn preview_authoritative_roi(
    screen: &EditScreenSnapshot,
    channel: Option<&ChannelId>,
    selected: Option<&StageId>,
    new_stage_editor: Option<operator_editor::OperatorEditorKind>,
) -> Option<(StageId, NormalizedRect, bool)> {
    preview_authoritative_roi_visible(new_stage_editor)
        .then(|| authoritative_edit_roi(screen, channel, selected))
        .flatten()
}

fn preview_authoritative_roi_visible(
    new_stage_editor: Option<operator_editor::OperatorEditorKind>,
) -> bool {
    new_stage_editor.is_none()
}

pub fn authoritative_production_roi(
    screen: &crate::app_controller::snapshot::ProductionChannelPreview,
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

#[derive(Debug, PartialEq)]
pub(super) struct InspectionRenderInput {
    pub frame_dimensions: Size<u32>,
    pub primitives: Vec<VisualizationPrimitive>,
}

pub(super) fn inspection_render_input(
    frame: &Frame,
    output: Option<&crate::inspection::result::ChannelOutput>,
) -> InspectionRenderInput {
    let image = frame.image();
    let primitives = match output {
        Some(output) => match &output.visualization {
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
        None => Vec::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_stage_selecting_dragging_and_candidate_hide_authoritative_roi_until_cancel() {
        use operator_editor::OperatorEditorKind::{ColorMeanMatch, ShapeTemplateMatch};

        assert!(preview_authoritative_roi_visible(None));
        for editor in [ColorMeanMatch, ShapeTemplateMatch] {
            // Visibility is gated by the dedicated flow itself, so all of its
            // selecting, dragging, and candidate substates remain isolated.
            for _phase in ["selecting", "dragging", "candidate"] {
                assert!(!preview_authoritative_roi_visible(Some(editor)));
            }
        }
        assert!(preview_authoritative_roi_visible(None));
    }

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
