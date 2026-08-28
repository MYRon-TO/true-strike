use std::time::{Duration, Instant};

use true_strike::config::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH};
use true_strike::domain::frame::{Frame, Rgb8Image};
use true_strike::domain::id::{FrameIdGenerator, StageId};
use true_strike::domain::time::UtcTimestamp;
use true_strike::inspection::cancellation::CancellationTrigger;
use true_strike::inspection::operator::{
    ArtifactProvider, OperatorExecutionContext, OperatorOutcome,
};
use true_strike::scheme::operators::color_mean_match::{
    ColorMeanMatchExecutable, ColorMeanMatchParameters, HsvTarget, HsvTolerance, NormalizedRoi,
    QualificationCheckpoint,
};

const SAMPLES: usize = 100;

struct NoArtifacts;
impl ArtifactProvider for NoArtifacts {}

fn main() {
    let width = u32::try_from(MAX_FRAME_WIDTH).unwrap();
    let height = u32::try_from(MAX_FRAME_HEIGHT).unwrap();
    let byte_count = usize::try_from(MAX_FRAME_WIDTH * MAX_FRAME_HEIGHT * 3).unwrap();
    let image = Rgb8Image::try_from_packed_bytes(width, height, vec![127; byte_count]).unwrap();
    let frame = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        image,
    );
    let executable = ColorMeanMatchExecutable::for_qualification(ColorMeanMatchParameters {
        roi: NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        target: HsvTarget {
            h_deg: 0.0,
            s: 0.0,
            v: 0.5,
        },
        tolerance: HsvTolerance {
            h_deg: 180.0,
            s: 1.0,
            v: 1.0,
        },
    });

    println!("color_mean_match cancellation qualification");
    println!(
        "arch={} os={}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!(
        "build=release frame={}x{} roi=full samples_per_point={SAMPLES}",
        width, height
    );

    let points = [
        QualificationCheckpoint::BeforeFirstPixel,
        QualificationCheckpoint::FirstRowInProgress,
        QualificationCheckpoint::MaximumRowWindow,
        QualificationCheckpoint::AfterRgbMeans,
        QualificationCheckpoint::BeforeStageOutput,
    ];
    let mut overall = Duration::ZERO;
    for point in points {
        let mut maximum = Duration::ZERO;
        for _ in 0..SAMPLES {
            let (trigger, observer) = CancellationTrigger::new();
            let stage_id = StageId::new("qualification").unwrap();
            let mut artifacts = NoArtifacts;
            let mut started = None;
            let mut hook = |seen| {
                if seen == point {
                    trigger.cancel();
                    started = Some(Instant::now());
                }
            };
            let outcome = executable.execute_for_qualification(
                OperatorExecutionContext {
                    stage_id: &stage_id,
                    frame: Some(&frame),
                    prior_outputs: &[],
                    artifacts: &mut artifacts,
                    cancellation: &observer,
                },
                &mut hook,
            );
            assert_eq!(outcome, OperatorOutcome::Cancelled);
            let elapsed = started.expect("qualification point was reached").elapsed();
            maximum = maximum.max(elapsed);
        }
        overall = overall.max(maximum);
        println!(
            "checkpoint={point:?} max_observed_ns={}",
            maximum.as_nanos()
        );
    }
    println!("overall_max_observed_ns={}", overall.as_nanos());
    println!(
        "declared_max_cancel_latency_ms=50 safety_margin_ns={}",
        Duration::from_millis(50)
            .checked_sub(overall)
            .expect("qualification exceeds declaration")
            .as_nanos()
    );
}
