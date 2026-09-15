//! Manual stage 5 hardware verification for the fixed production camera pipeline.

use std::{
    env,
    fs::File,
    io::{self, BufWriter, Write},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use true_strike_adapters::V4lCameraFactory;

use true_strike::{
    camera::{
        CameraActorProjection, OpenCameraResponse, StopCameraResponse, actor::spawn_camera_actor,
    },
    config::CAMERA_STOP_DEADLINE,
    domain::{id::FrameIdGenerator, time::SystemUtcClock},
    frame_store::{LatestFrameReader, latest_frame_store},
};

const DEFAULT_DURATION: Duration = Duration::from_secs(10 * 60);
const READ_INTERVAL: Duration = Duration::from_millis(500);
const DEFAULT_OUTPUT: &str = "/tmp/true-strike-camera-stage5-last.ppm";

#[derive(Debug, Eq, PartialEq)]
struct Options {
    duration: Duration,
    output: PathBuf,
}

fn parse_options(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut duration = DEFAULT_DURATION;
    let mut output = PathBuf::from(DEFAULT_OUTPUT);
    let mut args = args.into_iter();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--duration-seconds" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--duration-seconds requires a positive integer".to_owned())?;
                let seconds = value
                    .parse::<u64>()
                    .map_err(|_| "--duration-seconds requires a positive integer".to_owned())?;
                if seconds == 0 {
                    return Err("--duration-seconds requires a positive integer".to_owned());
                }
                duration = Duration::from_secs(seconds);
            }
            "--output" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--output requires a path".to_owned())?;
                if value.is_empty() {
                    return Err("--output requires a path".to_owned());
                }
                output = PathBuf::from(value);
            }
            "--help" | "-h" => {
                return Err(format!(
                    "usage: camera_stage5_verify [--duration-seconds N] [--output PATH]\n\
                     default duration: {} seconds; default output: {DEFAULT_OUTPUT}",
                    DEFAULT_DURATION.as_secs()
                ));
            }
            _ => return Err(format!("unknown argument: {argument}")),
        }
    }
    Ok(Options { duration, output })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = parse_options(env::args().skip(1)).unwrap_or_else(|message| {
        eprintln!("{message}");
        std::process::exit(2);
    });

    println!("stage 5 verification: /dev/video0, Video4Linux, MJPEG 1280x720 @ 30 fps");
    println!(
        "capture duration={}s, slow read interval={}ms",
        options.duration.as_secs(),
        READ_INTERVAL.as_millis()
    );

    let (writer, reader) = latest_frame_store();
    let actor = spawn_camera_actor(
        writer,
        Arc::new(V4lCameraFactory::new()),
        Arc::new(SystemUtcClock),
        FrameIdGenerator::new(),
    );
    let mut projection = actor.client.projection();
    assert_eq!(
        actor.client.open("/dev/video0".into()).await,
        OpenCameraResponse::CameraCapturing
    );
    assert_eq!(*projection.borrow(), CameraActorProjection::Capturing);

    let started = Instant::now();
    let mut reads = 0_u64;
    let mut observed = 0_u64;
    let mut jumps = 0_u64;
    let mut first_id = None;
    let mut last_id = None;
    let mut maximum_current_strong_count = 0_usize;
    while started.elapsed() < options.duration {
        tokio::time::sleep(READ_INTERVAL).await;
        reads += 1;
        if let Some(frame) = reader.latest() {
            let id = frame.frame_id().get();
            maximum_current_strong_count =
                maximum_current_strong_count.max(Arc::strong_count(&frame));
            if last_id != Some(id) {
                observed += 1;
                if let Some(previous) = last_id
                    && id > previous + 1
                {
                    jumps += id - previous - 1;
                }
                first_id.get_or_insert(id);
                last_id = Some(id);
            }
        }
    }

    let final_frame = require_latest(&reader)?;
    let current_strong_count = Arc::strong_count(&final_frame);
    write_ppm(&options.output, &final_frame)?;
    println!(
        "slow reads={reads}, distinct observed={observed}, skipped frame_ids={jumps}, first={first_id:?}, last={last_id:?}"
    );
    println!(
        "store-current Arc strong_count={current_strong_count}, maximum observed current strong_count={maximum_current_strong_count}"
    );

    let stop_started = Instant::now();
    let stop_response = tokio::time::timeout(CAMERA_STOP_DEADLINE, actor.client.stop())
        .await
        .expect("camera did not stop within the fixed 10 second deadline");
    let stop_elapsed = stop_started.elapsed();
    assert_eq!(stop_response, StopCameraResponse::CameraStopped);
    projection.changed().await?;
    assert_eq!(*projection.borrow(), CameraActorProjection::Stopped);
    println!("CameraStopped after {} ms", stop_elapsed.as_millis());
    assert!(stop_elapsed < CAMERA_STOP_DEADLINE);

    // CameraStopped already proves that the SDK device was closed and capture thread joined.
    // Stage 5 has no application shutdown coordinator, so explicitly cancel and join the now-idle
    // actor task rather than leaving its supervised handle detached.
    actor.completion.abort();
    let completion = actor.completion.await;
    assert!(completion.is_err_and(|error| error.is_cancelled()));

    println!(
        "saved final lossless RGB frame to {}",
        options.output.display()
    );
    println!(
        "Manual checks still required: inspect red/green/blue channels and image orientation, then run this command again sequentially to verify that the device reopens."
    );
    Ok(())
}

fn require_latest(
    reader: &LatestFrameReader,
) -> io::Result<Arc<true_strike::domain::frame::Frame>> {
    reader
        .latest()
        .ok_or_else(|| io::Error::other("no frame was published during the capture interval"))
}

fn write_ppm(path: &PathBuf, frame: &true_strike::domain::frame::Frame) -> io::Result<()> {
    let mut output = BufWriter::new(File::create(path)?);
    writeln!(
        output,
        "P6\n{} {}\n255",
        frame.image().width(),
        frame.image().height()
    )?;
    output.write_all(frame.image().pixels())?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_ten_minutes_and_fixed_output() {
        assert_eq!(
            parse_options(Vec::new()).unwrap(),
            Options {
                duration: DEFAULT_DURATION,
                output: PathBuf::from(DEFAULT_OUTPUT),
            }
        );
    }

    #[test]
    fn accepts_smoke_duration_and_output_without_opening_camera() {
        assert_eq!(
            parse_options([
                "--duration-seconds".to_owned(),
                "3".to_owned(),
                "--output".to_owned(),
                "/tmp/stage5.ppm".to_owned(),
            ])
            .unwrap(),
            Options {
                duration: Duration::from_secs(3),
                output: PathBuf::from("/tmp/stage5.ppm"),
            }
        );
    }

    #[test]
    fn rejects_invalid_arguments_without_opening_camera() {
        for args in [
            vec!["--duration-seconds".to_owned(), "0".to_owned()],
            vec!["--duration-seconds".to_owned(), "bad".to_owned()],
            vec!["--output".to_owned()],
            vec!["--unknown".to_owned()],
        ] {
            assert!(parse_options(args).is_err());
        }
    }
}
