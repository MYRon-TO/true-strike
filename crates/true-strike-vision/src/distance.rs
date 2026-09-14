//! Deterministic bounded 3-4 Chamfer distance transform.

use crate::execution_contracts::CancellationObserver;

pub const CHAMFER_AXIS_COST: u8 = 3;
pub const CHAMFER_DIAGONAL_COST: u8 = 4;
pub const MAX_DISTANCE_PX: u8 = 8;
pub const MAX_CHAMFER_DISTANCE: u8 = CHAMFER_AXIS_COST * MAX_DISTANCE_PX;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DistanceMap {
    width: usize,
    values: Vec<u8>,
}

impl DistanceMap {
    pub fn width(&self) -> usize {
        self.width
    }
    pub fn height(&self) -> usize {
        self.values.len() / self.width
    }
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.values[y * self.width + x]
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DistanceOutcome {
    Completed(DistanceMap),
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[doc(hidden)]
pub enum DistanceCheckpoint {
    ForwardRows,
    ReverseRows,
}

pub fn distance_transform(
    edges: &[bool],
    width: usize,
    height: usize,
    cancellation: Option<&CancellationObserver>,
) -> DistanceOutcome {
    distance_transform_with_hook(edges, width, height, cancellation, &mut |_| {})
}

#[doc(hidden)]
pub fn distance_transform_with_hook(
    edges: &[bool],
    width: usize,
    height: usize,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(DistanceCheckpoint),
) -> DistanceOutcome {
    assert!(width > 0 && height > 0 && width.checked_mul(height) == Some(edges.len()));
    let mut values: Vec<u8> = edges
        .iter()
        .map(|&edge| if edge { 0 } else { MAX_CHAMFER_DISTANCE })
        .collect();
    for y in 0..height {
        if y.is_multiple_of(32) && checkpoint(DistanceCheckpoint::ForwardRows, cancellation, hook) {
            return DistanceOutcome::Cancelled;
        }
        for x in 0..width {
            let i = y * width + x;
            if x > 0 {
                lower(&mut values, i, i - 1, CHAMFER_AXIS_COST);
            }
            if y > 0 {
                lower(&mut values, i, i - width, CHAMFER_AXIS_COST);
                if x > 0 {
                    lower(&mut values, i, i - width - 1, CHAMFER_DIAGONAL_COST);
                }
                if x + 1 < width {
                    lower(&mut values, i, i - width + 1, CHAMFER_DIAGONAL_COST);
                }
            }
        }
    }
    for y in (0..height).rev() {
        if y.is_multiple_of(32) && checkpoint(DistanceCheckpoint::ReverseRows, cancellation, hook) {
            return DistanceOutcome::Cancelled;
        }
        for x in (0..width).rev() {
            let i = y * width + x;
            if x + 1 < width {
                lower(&mut values, i, i + 1, CHAMFER_AXIS_COST);
            }
            if y + 1 < height {
                lower(&mut values, i, i + width, CHAMFER_AXIS_COST);
                if x > 0 {
                    lower(&mut values, i, i + width - 1, CHAMFER_DIAGONAL_COST);
                }
                if x + 1 < width {
                    lower(&mut values, i, i + width + 1, CHAMFER_DIAGONAL_COST);
                }
            }
        }
    }
    DistanceOutcome::Completed(DistanceMap { width, values })
}

fn lower(values: &mut [u8], target: usize, source: usize, cost: u8) {
    values[target] = values[target].min(
        values[source]
            .saturating_add(cost)
            .min(MAX_CHAMFER_DISTANCE),
    );
}

fn checkpoint(
    kind: DistanceCheckpoint,
    cancellation: Option<&CancellationObserver>,
    hook: &mut dyn FnMut(DistanceCheckpoint),
) -> bool {
    hook(kind);
    cancellation.is_some_and(CancellationObserver::is_cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution_contracts::CancellationTrigger;

    #[test]
    fn hand_computed_single_center_point_uses_three_four_weights() {
        let mut edges = vec![false; 25];
        edges[12] = true;
        let DistanceOutcome::Completed(map) = distance_transform(&edges, 5, 5, None) else {
            panic!()
        };
        assert_eq!(
            (map.get(2, 2), map.get(2, 1), map.get(1, 1), map.get(0, 2)),
            (0, 3, 4, 6)
        );
        assert_eq!(
            map.values,
            vec![
                8, 7, 6, 7, 8, 7, 4, 3, 4, 7, 6, 3, 0, 3, 6, 7, 4, 3, 4, 7, 8, 7, 6, 7, 8
            ]
        );
    }

    #[test]
    fn boundary_and_no_edge_are_bounded() {
        let mut edges = vec![false; 25];
        edges[0] = true;
        let DistanceOutcome::Completed(map) = distance_transform(&edges, 5, 5, None) else {
            panic!()
        };
        assert_eq!(map.get(0, 0), 0);
        assert_eq!(map.get(4, 4), 16);
        let DistanceOutcome::Completed(empty) = distance_transform(&[false; 25], 5, 5, None) else {
            panic!()
        };
        assert!(empty.values.iter().all(|&v| v == MAX_CHAMFER_DISTANCE));
    }

    #[test]
    fn cancellation_does_not_publish_a_map() {
        let (trigger, observer) = CancellationTrigger::new();
        trigger.cancel();
        assert_eq!(
            distance_transform(&[false; 25], 5, 5, Some(&observer)),
            DistanceOutcome::Cancelled
        );
    }

    #[test]
    fn cancellation_hooks_do_not_publish_partial_maps() {
        for target in [
            DistanceCheckpoint::ForwardRows,
            DistanceCheckpoint::ReverseRows,
        ] {
            let (trigger, observer) = CancellationTrigger::new();
            let outcome =
                distance_transform_with_hook(&[false; 25], 5, 5, Some(&observer), &mut |seen| {
                    if seen == target {
                        trigger.cancel();
                    }
                });
            assert_eq!(outcome, DistanceOutcome::Cancelled);
        }
    }
}
