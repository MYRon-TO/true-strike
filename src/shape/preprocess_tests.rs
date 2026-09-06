use super::*;
use crate::domain::{
    frame::{Frame, Rgb8Image},
    id::FrameIdGenerator,
    time::UtcTimestamp,
};
use crate::inspection::cancellation::CancellationTrigger;

fn frame(width: u32, height: u32, gray: impl Fn(u32, u32) -> u8) -> Frame {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let value = gray(x, y);
            pixels.extend_from_slice(&[value, value, value]);
        }
    }
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
    )
}

fn full_roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    }
}

#[test]
fn bt601_gray_and_separable_binomial_have_hand_calculated_values() {
    assert_eq!(bt601_gray([255, 0, 0]), 77);
    assert_eq!(bt601_gray([0, 255, 0]), 149);
    assert_eq!(bt601_gray([0, 0, 255]), 29);
    assert_eq!(bt601_gray([128, 64, 32]), 80);

    let input = [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let output = smooth(&input, 5, 5, None, &mut |_| {}).unwrap().unwrap();
    assert_eq!(
        output,
        [
            1, 4, 6, 4, 1, 4, 16, 24, 16, 4, 6, 24, 36, 24, 6, 4, 16, 24, 16, 4, 1, 4, 6, 4, 1
        ]
    );
}

#[test]
fn clamp_to_edge_and_minimum_matrix_are_fixed() {
    assert_eq!(
        smooth(&[123], 1, 1, None, &mut |_| {}).unwrap(),
        Some(vec![123])
    );
    assert_eq!(clamp_offset(0, 0, 3), 0);
    assert_eq!(clamp_offset(2, 4, 3), 2);
}

#[test]
fn four_gradient_directions_and_corner_boundaries_are_quantized() {
    assert_eq!(quantize(10, 1), Direction::Horizontal);
    assert_eq!(quantize(1, 10), Direction::Vertical);
    assert_eq!(quantize(10, 10), Direction::DownRight);
    assert_eq!(quantize(10, -10), Direction::DownLeft);
    let corner = sobel_nms(&[0, 255, 255, 255], 2, 2, None, &mut |_| {})
        .unwrap()
        .unwrap();
    assert_eq!(corner.len(), 4);
    assert!(corner.iter().any(|&value| value > 0));
}

#[test]
fn hysteresis_keeps_all_disconnected_contours_in_row_major_order() {
    let mut nms = vec![0; 8 * 6];
    for index in [0, 1, 8, 9, 38, 39, 46, 47] {
        nms[index] = 250;
    }
    nms[2] = 120;
    let edges = hysteresis(&nms, 8, 6, EdgeThresholds::default(), None, &mut |_| {})
        .unwrap()
        .unwrap();
    let positions: Vec<_> = edges
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| v.then_some(i))
        .collect();
    assert_eq!(positions, vec![0, 1, 2, 8, 9, 38, 39, 46, 47]);
}

#[test]
fn roi_floor_ceil_thresholds_and_empty_or_sparse_inputs_have_stable_errors() {
    let image = frame(10, 10, |x, _| if x >= 5 { 255 } else { 0 });
    let roi = NormalizedRoi {
        x: 0.11,
        y: 0.11,
        width: 0.11,
        height: 0.11,
    };
    assert_eq!(raster_edge(roi.x, 10, f64::floor), Ok(1));
    assert_eq!(raster_edge(roi.x + roi.width, 10, f64::ceil), Ok(3));
    assert_eq!(
        extract_shape_template(&image, full_roi(), EdgeThresholds { low: 0, high: 1 }, None),
        ExtractionOutcome::Failed(ExtractionError::InvalidThresholds)
    );
    let blank = frame(8, 8, |_, _| 0);
    assert_eq!(
        extract_shape_template(&blank, full_roi(), EdgeThresholds::default(), None),
        ExtractionOutcome::Failed(ExtractionError::NoEdges)
    );
    let empty = NormalizedRoi {
        x: 0.5,
        y: 0.5,
        width: 0.0,
        height: 0.0,
    };
    assert_eq!(
        extract_shape_template(&blank, empty, EdgeThresholds::default(), None),
        ExtractionOutcome::Failed(ExtractionError::InvalidRoiEdge)
    );
}

#[test]
fn dense_edge_count_is_rejected_without_sampling_or_truncation() {
    let nms = vec![2040; MAX_EDGE_POINTS + 1];
    let edges = hysteresis(
        &nms,
        MAX_EDGE_POINTS + 1,
        1,
        EdgeThresholds::default(),
        None,
        &mut |_| {},
    )
    .unwrap()
    .unwrap();
    assert_eq!(edges.iter().filter(|&&v| v).count(), MAX_EDGE_POINTS + 1);
    let dense = frame(256, 128, |x, _| if x % 4 < 2 { 255 } else { 0 });
    assert_eq!(
        extract_shape_template(&dense, full_roi(), EdgeThresholds { low: 1, high: 1 }, None),
        ExtractionOutcome::Failed(ExtractionError::TooManyEdges)
    );
}

#[test]
fn repeated_interior_extraction_is_identical_and_row_major() {
    let image = frame(64, 64, |x, y| {
        if (4..60).contains(&x) && (4..60).contains(&y) && (x % 8 < 4 || y % 8 < 4) {
            255
        } else {
            0
        }
    });
    let first = extract_shape_template(&image, full_roi(), EdgeThresholds::default(), None);
    let second = extract_shape_template(&image, full_roi(), EdgeThresholds::default(), None);
    assert_eq!(first, second);
    let ExtractionOutcome::Completed(extraction) = first else {
        panic!("fixture should extract")
    };
    assert!(
        extraction
            .template
            .edge_points()
            .windows(2)
            .all(|pair| (pair[0].y, pair[0].x) < (pair[1].y, pair[1].x))
    );
    assert_eq!(
        (
            extraction.template.canonical_width(),
            extraction.template.canonical_height()
        ),
        (64, 64)
    );
    let points = extraction.template.edge_points();
    assert_eq!(extraction.edge_count, points.len());
    assert_eq!(extraction.edge_density, points.len() as f64 / (64.0 * 64.0));
    assert_eq!(
        extraction.template_bounds,
        ShapeTemplateBounds {
            min_x: points.iter().map(|point| point.x).min().unwrap(),
            min_y: points.iter().map(|point| point.y).min().unwrap(),
            max_x: points.iter().map(|point| point.x).max().unwrap(),
            max_y: points.iter().map(|point| point.y).max().unwrap(),
        }
    );
}

#[test]
fn boundary_guard_filters_four_sides_and_preserves_exact_interior_boundary() {
    let mut edges = vec![true; 12 * 12];
    let stats = filter_boundary_edges(&mut edges, 12, 12);
    assert_eq!(stats, (144, 128));
    assert_eq!(edges.iter().filter(|&&edge| edge).count(), 16);
    for y in 0..12 {
        for x in 0..12 {
            assert_eq!(
                edges[y * 12 + x],
                (4..8).contains(&x) && (4..8).contains(&y)
            );
        }
    }
}

#[test]
fn contours_crossing_roi_are_accepted_after_boundary_filtering() {
    let width = 48;
    let height = 20;
    let mut edges = vec![false; width * height];
    for y in [8, 10] {
        for x in 0..width {
            edges[y * width + x] = true;
        }
    }
    assert_eq!(filter_boundary_edges(&mut edges, width, height), (96, 16));
    let points = edge_points(&edges, width, height).unwrap();
    assert_eq!(points.len(), 80);
    assert!(points.iter().all(|point| {
        usize::from(point.x) >= EDGE_GUARD_PX
            && usize::from(point.x) < width - EDGE_GUARD_PX
            && usize::from(point.y) >= EDGE_GUARD_PX
            && usize::from(point.y) < height - EDGE_GUARD_PX
    }));
}

#[test]
fn raw_edge_overflow_is_allowed_when_guard_filter_keeps_a_bounded_template() {
    let width = 1280;
    let height = 20;
    let mut edges = vec![false; width * height];
    for y in 0..EDGE_GUARD_PX {
        edges[y * width..(y + 1) * width].fill(true);
    }
    for y in height - EDGE_GUARD_PX..height {
        edges[y * width..(y + 1) * width].fill(true);
    }
    edges[10 * width + EDGE_GUARD_PX..10 * width + EDGE_GUARD_PX + MIN_EDGE_POINTS].fill(true);

    let (raw, filtered) = filter_boundary_edges(&mut edges, width, height);
    assert!(raw > MAX_EDGE_POINTS);
    assert_eq!(filtered, 2 * EDGE_GUARD_PX * width);
    assert_eq!(
        edge_points(&edges, width, height).unwrap().len(),
        MIN_EDGE_POINTS
    );
}

#[test]
fn effective_edge_count_retains_existing_zero_few_and_too_many_order() {
    assert_eq!(
        edge_points(&[false; 64], 64, 1),
        Err(ExtractionError::NoEdges)
    );
    let mut few = vec![false; 64];
    few[..MIN_EDGE_POINTS - 1].fill(true);
    assert_eq!(edge_points(&few, 64, 1), Err(ExtractionError::TooFewEdges));
    let too_many = vec![true; MAX_EDGE_POINTS + 1];
    assert_eq!(
        edge_points(&too_many, MAX_EDGE_POINTS + 1, 1),
        Err(ExtractionError::TooManyEdges)
    );
}

#[test]
fn cancellation_at_every_reached_checkpoint_never_publishes_a_template() {
    let checkpoints = [
        PreprocessCheckpoint::RoiRows,
        PreprocessCheckpoint::HorizontalSmoothRows,
        PreprocessCheckpoint::VerticalSmoothRows,
        PreprocessCheckpoint::SobelNmsRows,
        PreprocessCheckpoint::HysteresisQueue,
        PreprocessCheckpoint::BeforeTemplate,
    ];
    for target in checkpoints {
        let image = frame(64, 64, |x, y| {
            if (4..60).contains(&x) && (4..60).contains(&y) && (x % 8 < 4 || y % 8 < 4) {
                255
            } else {
                0
            }
        });
        let (trigger, observer) = CancellationTrigger::new();
        let mut reached = false;
        let outcome = extract_shape_template_with_hook(
            &image,
            full_roi(),
            EdgeThresholds::default(),
            Some(&observer),
            &mut |checkpoint| {
                if checkpoint == target {
                    reached = true;
                    trigger.cancel();
                }
            },
        );
        assert!(reached, "checkpoint {target:?} was not reached");
        assert_eq!(outcome, ExtractionOutcome::Cancelled);
    }
}
