use super::*;
use crate::inspection::cancellation::CancellationTrigger;

use crate::domain::{frame::Frame, id::FrameIdGenerator, time::UtcTimestamp};
use crate::shape::preprocess::{EDGE_GUARD_PX, ExtractionOutcome, extract_shape_template};
use std::{fs, path::Path};

fn fixture_frame(name: &str) -> Frame {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/shape")
        .join(name);
    let image = crate::shape::netpbm::parse_netpbm(&fs::read(path).unwrap()).unwrap();
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        image,
    )
}

fn fixture_roi() -> NormalizedRoi {
    NormalizedRoi {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    }
}

#[test]
fn recommended_defaults_preserve_approved_hard_limits() {
    let defaults = MatchParameters::default();
    let actual = (
        defaults.maximum_translation_x_px,
        defaults.maximum_translation_y_px,
        defaults.maximum_rotation_deg,
    );
    assert_eq!(actual, (15, 15, 5.0));
    assert!(valid_parameters(MatchParameters {
        maximum_translation_x_px: 16,
        maximum_translation_y_px: 16,
        maximum_rotation_deg: 8.0,
        ..defaults
    }));
}

#[test]
fn synthetic_fixtures_have_stable_production_classifications() {
    let standard = fixture_frame("standard.pgm");
    let ExtractionOutcome::Completed(extraction) =
        extract_shape_template(&standard, fixture_roi(), EdgeThresholds::default(), None)
    else {
        panic!("standard fixture must extract");
    };
    let template = extraction.template;
    eprintln!("standard effective edges: {}", template.edge_points().len());

    for (name, expected_match) in [
        ("standard.pgm", true),
        ("translate-positive.pgm", true),
        ("translate-negative.pgm", true),
        ("rotate-positive.pgm", true),
        ("rotate-negative.pgm", true),
        ("translation-over-limit.pgm", false),
        ("rotation-over-limit.pgm", false),
        ("partial-missing.pgm", false),
        ("extra-edges.pgm", false),
        ("similar-wrong.pgm", false),
    ] {
        let outcome = match_shape_template(
            &fixture_frame(name),
            fixture_roi(),
            &template,
            EdgeThresholds::default(),
            MatchParameters::default(),
            None,
        );
        let MatchingOutcome::Completed(result) = outcome else {
            panic!("{name}: unexpected {outcome:?}");
        };
        eprintln!("{name}: {result:?}");
        assert_eq!(result.matched, expected_match, "{name}: {result:?}");
    }

    for (name, expected) in [
        ("empty-edges.pgm", ExtractionError::NoEdges),
        ("sparse.pgm", ExtractionError::TooFewEdges),
        ("dense.pgm", ExtractionError::TooManyEdges),
    ] {
        let outcome = extract_shape_template(
            &fixture_frame(name),
            fixture_roi(),
            EdgeThresholds::default(),
            None,
        );
        eprintln!("{name}: {outcome:?}");
        assert_eq!(outcome, ExtractionOutcome::Failed(expected), "{name}");
    }

    let ExtractionOutcome::Completed(touching) = extract_shape_template(
        &fixture_frame("touching-border.pgm"),
        fixture_roi(),
        EdgeThresholds::default(),
        None,
    ) else {
        panic!("touching-border.pgm must extract after boundary filtering");
    };
    assert!(touching.border_filtered_edge_count > 0);
    assert!(touching.template.edge_points().iter().all(|point| {
        usize::from(point.x) >= EDGE_GUARD_PX
            && usize::from(point.y) >= EDGE_GUARD_PX
            && usize::from(point.x)
                < usize::from(touching.template.canonical_width()) - EDGE_GUARD_PX
            && usize::from(point.y)
                < usize::from(touching.template.canonical_height()) - EDGE_GUARD_PX
    }));

    for (name, expected_count) in [("empty-edges.pgm", 0), ("sparse.pgm", 8)] {
        let raster = preprocess_edges(
            &fixture_frame(name),
            fixture_roi(),
            EdgeThresholds::default(),
            None,
            &mut |_| {},
        )
        .unwrap()
        .unwrap();
        let count = raster.edges.iter().filter(|&&edge| edge).count();
        eprintln!("{name}: {count} effective edges");
        assert_eq!(count, expected_count);
    }
    let dense = preprocess_edges(
        &fixture_frame("dense.pgm"),
        fixture_roi(),
        EdgeThresholds::default(),
        None,
        &mut |_| {},
    )
    .unwrap()
    .unwrap();
    let dense_count = dense.edges.iter().filter(|&&edge| edge).count();
    eprintln!("dense.pgm: {dense_count} effective edges");
    assert!(dense_count > 8192);
}
fn template() -> ShapeTemplate {
    let mut points = Vec::new();
    for x in 6..=22 {
        points.push(EdgePoint { x, y: 6 });
    }
    for y in 7..=22 {
        points.push(EdgePoint { x: 6, y });
    }
    for x in 7..=16 {
        points.push(EdgePoint { x, y: 22 });
    }
    points.sort_by_key(|p| (p.y, p.x));
    ShapeTemplate::new(32, 32, points).unwrap()
}

fn raster_for(t: &ShapeTemplate, c: Candidate) -> RasterizedEdges {
    let mut edges = vec![false; 32 * 32];
    let center = centroid(t.edge_points());
    for &point in t.edge_points() {
        let (x, y) = transformed(c, point, center);
        if (0..32).contains(&x) && (0..32).contains(&y) {
            edges[y as usize * 32 + x as usize] = true;
        }
    }
    RasterizedEdges {
        width: 32,
        height: 32,
        edges,
        raw_edge_count: 0,
        border_filtered_edge_count: 0,
    }
}

fn result(raster: &RasterizedEdges, template: &ShapeTemplate, p: MatchParameters) -> MatchResult {
    let MatchingOutcome::Completed(result) = match_edges(raster, template, p, None, &mut |_| {})
    else {
        panic!()
    };
    let candidate = Candidate {
        tx: result.translation_x as i16,
        ty: result.translation_y as i16,
        rotation_quarters: (result.rotation_deg * 4.0) as i16,
    };
    let center = centroid(template.edge_points());
    let expected: Vec<_> = template
        .edge_points()
        .iter()
        .map(|&point| {
            let (x, y) = transformed(candidate, point, center);
            TransformedPoint { x, y }
        })
        .collect();
    assert_eq!(result.transformed_template_points, expected);
    assert_eq!(
        result.missing_template_points.len(),
        ((1.0 - result.edge_coverage) * template.edge_points().len() as f64).round() as usize
    );
    assert_eq!(1.0 - result.missing_ratio, result.edge_coverage);
    result
}

#[test]
fn fewer_than_minimum_test_edges_return_the_fixed_completed_mismatch() {
    let template = template();
    let parameters = MatchParameters {
        maximum_translation_x_px: 0,
        maximum_translation_y_px: 0,
        maximum_rotation_deg: 0.0,
        ..Default::default()
    };
    let expected = MatchResult {
        matched: false,
        score: 8.0,
        translation_x: 0.0,
        translation_y: 0.0,
        rotation_deg: 0.0,
        edge_coverage: 0.0,
        missing_ratio: 1.0,
        extra_edge_ratio: 0.0,
        transformed_template_points: template
            .edge_points()
            .iter()
            .map(|point| TransformedPoint {
                x: i32::from(point.x),
                y: i32::from(point.y),
            })
            .collect(),
        missing_template_points: template
            .edge_points()
            .iter()
            .map(|point| TransformedPoint {
                x: i32::from(point.x),
                y: i32::from(point.y),
            })
            .collect(),
    };

    for edge_count in [0, 1, MIN_EDGE_POINTS - 1] {
        let mut raster = RasterizedEdges {
            width: 32,
            height: 32,
            edges: vec![false; 32 * 32],
            raw_edge_count: 0,
            border_filtered_edge_count: 0,
        };
        for point in template.edge_points().iter().take(edge_count) {
            raster.edges[usize::from(point.y) * raster.width + usize::from(point.x)] = true;
        }
        assert_eq!(result(&raster, &template, parameters), expected);
    }

    let mut raster = RasterizedEdges {
        width: 32,
        height: 32,
        edges: vec![false; 32 * 32],
        raw_edge_count: 0,
        border_filtered_edge_count: 0,
    };
    for point in template.edge_points().iter().take(MIN_EDGE_POINTS) {
        raster.edges[usize::from(point.y) * raster.width + usize::from(point.x)] = true;
    }
    let mut searched = false;
    let outcome = match_edges(&raster, &template, parameters, None, &mut |checkpoint| {
        searched |= checkpoint == MatchingCheckpoint::SearchCandidates;
    });
    assert!(matches!(outcome, MatchingOutcome::Completed(_)));
    assert!(searched, "the minimum edge count must enter the search");
}

#[test]
fn candidate_order_is_exact_and_fine_candidates_are_unique_and_clipped() {
    let p = MatchParameters {
        maximum_translation_x_px: 1,
        maximum_translation_y_px: 1,
        maximum_rotation_deg: 0.25,
        ..Default::default()
    };
    let all = candidates(p, false);
    assert_eq!(
        all[0],
        Candidate {
            tx: 0,
            ty: 0,
            rotation_quarters: 0
        }
    );
    assert_eq!(
        all[1],
        Candidate {
            tx: -1,
            ty: 0,
            rotation_quarters: 0
        }
    );
    assert!(
        all.windows(2)
            .all(|w| candidate_cmp(&w[0], &w[1]) == Ordering::Less)
    );
    assert!(all.iter().all(|&c| within(c, p)));
    let seeds = [
        Candidate {
            tx: 1,
            ty: 1,
            rotation_quarters: 1,
        },
        Candidate {
            tx: 1,
            ty: 1,
            rotation_quarters: 1,
        },
        Candidate {
            tx: -1,
            ty: -1,
            rotation_quarters: -1,
        },
    ];
    let refined = refine_candidates(&seeds, p);
    assert!(refined.windows(2).all(|w| w[0] != w[1]));
    assert!(refined.iter().all(|&candidate| within(candidate, p)));
}

#[test]
fn finds_positive_and_negative_x_y_translation() {
    let t = template();
    for &(tx, ty) in &[(3, 2), (-3, -2), (2, -3), (-2, 3)] {
        let r = result(
            &raster_for(
                &t,
                Candidate {
                    tx,
                    ty,
                    rotation_quarters: 0,
                },
            ),
            &t,
            Default::default(),
        );
        assert!(r.matched, "{tx},{ty}: {r:?}");
        assert_eq!(
            (r.translation_x, r.translation_y),
            (f64::from(tx), f64::from(ty))
        );
    }
}

#[test]
fn positive_rotation_is_clockwise_and_negative_is_counterclockwise() {
    let t = template();
    for &rq in &[16, -16] {
        let r = result(
            &raster_for(
                &t,
                Candidate {
                    tx: 0,
                    ty: 0,
                    rotation_quarters: rq,
                },
            ),
            &t,
            Default::default(),
        );
        assert!(r.matched, "{r:?}");
        assert_eq!(r.rotation_deg.signum(), f64::from(rq).signum());
        assert!((r.rotation_deg - f64::from(rq) * 0.25).abs() <= 0.25);
    }
}

#[test]
fn transformations_inside_limits_match_and_outside_do_not() {
    let t = template();
    let p = MatchParameters {
        maximum_translation_x_px: 4,
        maximum_translation_y_px: 4,
        maximum_rotation_deg: 3.0,
        maximum_match_distance: 1.0,
        ..Default::default()
    };
    let inside = result(
        &raster_for(
            &t,
            Candidate {
                tx: 4,
                ty: -4,
                rotation_quarters: 12,
            },
        ),
        &t,
        p,
    );
    assert!(inside.matched);
    assert!(inside.translation_x.abs() <= f64::from(p.maximum_translation_x_px));
    assert!(inside.translation_y.abs() <= f64::from(p.maximum_translation_y_px));
    assert!(inside.rotation_deg.abs() <= p.maximum_rotation_deg);
    let translation_outside = result(
        &raster_for(
            &t,
            Candidate {
                tx: 6,
                ty: 6,
                rotation_quarters: 0,
            },
        ),
        &t,
        p,
    );
    assert!(!translation_outside.matched);
    assert!(translation_outside.score > 0.0);
    assert!(translation_outside.translation_x.abs() <= f64::from(p.maximum_translation_x_px));
    assert!(translation_outside.translation_y.abs() <= f64::from(p.maximum_translation_y_px));
    assert!(translation_outside.rotation_deg.abs() <= p.maximum_rotation_deg);

    let rotation_outside = result(
        &raster_for(
            &t,
            Candidate {
                tx: 0,
                ty: 0,
                rotation_quarters: 180,
            },
        ),
        &t,
        p,
    );
    assert!(!rotation_outside.matched);
    assert!(rotation_outside.score > 0.0);
    assert!(rotation_outside.translation_x.abs() <= f64::from(p.maximum_translation_x_px));
    assert!(rotation_outside.translation_y.abs() <= f64::from(p.maximum_translation_y_px));
    assert!(rotation_outside.rotation_deg.abs() <= p.maximum_rotation_deg);
}

#[test]
fn hand_computed_small_matrix_has_exact_scoring_components() {
    let points = [EdgePoint { x: 2, y: 2 }, EdgePoint { x: 3, y: 2 }];
    let mut edges = vec![false; 25];
    edges[2 * 5 + 2] = true;
    edges[4 * 5] = true;
    let DistanceOutcome::Completed(map) = distance_transform(&edges, 5, 5, None) else {
        panic!()
    };
    let candidate = Candidate {
        tx: 0,
        ty: 0,
        rotation_quarters: 0,
    };
    let center = centroid(&points);
    let mut measured = measure_forward(candidate, &points, center, &map);
    let raster = RasterizedEdges {
        width: 5,
        height: 5,
        edges,
        raw_edge_count: 0,
        border_filtered_edge_count: 0,
    };
    measured.extra = reverse_extra(candidate, &points, center, &raster);
    measured.score = (measured.forward + 2.0 * measured.extra).min(8.0);
    assert!((measured.forward - 0.5).abs() < f64::EPSILON);
    assert!((measured.coverage - 1.0).abs() < f64::EPSILON);
    assert!(measured.missing.abs() < f64::EPSILON);
    assert!((measured.extra - 0.5).abs() < f64::EPSILON);
    assert!((measured.score - 1.5).abs() < f64::EPSILON);
}

#[test]
fn missing_edges_reduce_coverage_and_increase_missing_ratio() {
    let t = template();
    let full = raster_for(
        &t,
        Candidate {
            tx: 0,
            ty: 0,
            rotation_quarters: 0,
        },
    );
    let mut partial = full.clone();
    for point in t.edge_points().iter().take(20) {
        partial.edges[usize::from(point.y) * 32 + usize::from(point.x)] = false;
    }
    let a = result(&full, &t, Default::default());
    let b = result(&partial, &t, Default::default());
    assert!(b.edge_coverage < a.edge_coverage);
    assert!(b.missing_ratio > a.missing_ratio);
}

#[test]
fn extra_edges_raise_reverse_penalty_and_wrong_partial_pattern_fails() {
    let t = template();
    let full = raster_for(
        &t,
        Candidate {
            tx: 0,
            ty: 0,
            rotation_quarters: 0,
        },
    );
    let mut extra = full.clone();
    for y in 10..=18 {
        extra.edges[y * 32 + 18] = true;
    }
    let a = result(&full, &t, Default::default());
    let b = result(&extra, &t, Default::default());
    assert!(b.extra_edge_ratio > a.extra_edge_ratio);
    assert!(b.score > a.score);
    let mut wrong = RasterizedEdges {
        width: 32,
        height: 32,
        edges: vec![false; 1024],
        raw_edge_count: 0,
        border_filtered_edge_count: 0,
    };
    for &point in t.edge_points().iter().take(12) {
        wrong.edges[usize::from(point.y) * 32 + usize::from(point.x)] = true;
    }
    for y in 8..=22 {
        wrong.edges[y * 32 + 18] = true;
    }
    assert!(!result(&wrong, &t, Default::default()).matched);
}

#[test]
fn ties_choose_zero_and_runs_are_field_identical() {
    let t = template();
    let raster = raster_for(
        &t,
        Candidate {
            tx: 0,
            ty: 0,
            rotation_quarters: 0,
        },
    );
    let p = MatchParameters {
        maximum_match_distance: 8.0,
        minimum_edge_coverage: 0.0,
        maximum_missing_ratio: 1.0,
        ..Default::default()
    };
    let a = result(&raster, &t, p);
    let b = result(&raster, &t, p);
    assert_eq!(a, b);
    assert_eq!(
        (a.translation_x, a.translation_y, a.rotation_deg),
        (0.0, 0.0, 0.0)
    );
}

#[test]
fn fewer_than_minimum_test_edges_are_fixed_non_matches_at_permissive_limits() {
    let t = template();
    let parameters = MatchParameters {
        maximum_match_distance: 8.0,
        minimum_edge_coverage: 0.0,
        maximum_missing_ratio: 1.0,
        ..Default::default()
    };

    for edge_count in [0, 1, 31] {
        let mut raster = RasterizedEdges {
            width: 32,
            height: 32,
            edges: vec![false; 1024],
            raw_edge_count: 0,
            border_filtered_edge_count: 0,
        };
        for &point in t.edge_points().iter().take(edge_count) {
            raster.edges[usize::from(point.y) * 32 + usize::from(point.x)] = true;
        }

        let r = result(&raster, &t, parameters);
        assert_eq!(
            r,
            MatchResult {
                matched: false,
                score: 8.0,
                translation_x: 0.0,
                translation_y: 0.0,
                rotation_deg: 0.0,
                edge_coverage: 0.0,
                missing_ratio: 1.0,
                extra_edge_ratio: 0.0,
                transformed_template_points: t
                    .edge_points()
                    .iter()
                    .map(|point| TransformedPoint {
                        x: i32::from(point.x),
                        y: i32::from(point.y),
                    })
                    .collect(),
                missing_template_points: t
                    .edge_points()
                    .iter()
                    .map(|point| TransformedPoint {
                        x: i32::from(point.x),
                        y: i32::from(point.y),
                    })
                    .collect(),
            },
            "edge count {edge_count}"
        );
    }
}

#[test]
fn minimum_test_edges_enter_normal_matching_formula() {
    let t = template();
    let mut raster = RasterizedEdges {
        width: 32,
        height: 32,
        edges: vec![false; 1024],
        raw_edge_count: 0,
        border_filtered_edge_count: 0,
    };
    for &point in t.edge_points().iter().take(MIN_EDGE_POINTS) {
        raster.edges[usize::from(point.y) * 32 + usize::from(point.x)] = true;
    }
    let parameters = MatchParameters {
        maximum_match_distance: 8.0,
        minimum_edge_coverage: 0.0,
        maximum_missing_ratio: 1.0,
        ..Default::default()
    };

    assert!(result(&raster, &t, parameters).matched);
}

#[test]
fn cancellation_at_search_reverse_and_output_publishes_nothing() {
    let t = template();
    let raster = raster_for(
        &t,
        Candidate {
            tx: 0,
            ty: 0,
            rotation_quarters: 0,
        },
    );
    for target in [
        MatchingCheckpoint::SearchCandidates,
        MatchingCheckpoint::ReverseCandidate,
        MatchingCheckpoint::BeforeOutput,
    ] {
        let (trigger, observer) = CancellationTrigger::new();
        let outcome = match_edges(
            &raster,
            &t,
            Default::default(),
            Some(&observer),
            &mut |seen| {
                if seen == target {
                    trigger.cancel();
                }
            },
        );
        assert_eq!(outcome, MatchingOutcome::Cancelled);
    }
}

#[test]
fn rounding_is_half_away_from_zero() {
    assert_eq!(
        (
            round_away(1.5),
            round_away(-1.5),
            round_away(1.49),
            round_away(-1.49)
        ),
        (2, -2, 1, -1)
    );
}
