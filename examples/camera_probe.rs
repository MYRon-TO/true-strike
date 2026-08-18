//! Repeatable qualification probe for the fixed `/dev/video0` development camera.

use std::cmp::Reverse;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::query;
use nokhwa::utils::{ApiBackend, CameraFormat, CameraIndex, RequestedFormat, RequestedFormatType};

const REQUIRED_DEVICE: &str = "/dev/video0";
const STABILITY_FRAMES: usize = 30;
const SAMPLE_PATH: &str = "/tmp/true-strike-camera-probe.ppm";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Candidate {
    format: CameraFormat,
}

impl Candidate {
    fn pixel_count(self) -> Result<u64, Box<dyn Error>> {
        u64::from(self.format.width())
            .checked_mul(u64::from(self.format.height()))
            .ok_or_else(|| "candidate pixel count overflow".into())
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let device = parse_device()?;
    let index = index_for_device(device)?;
    let cameras = query(ApiBackend::Video4Linux)?;
    let info = cameras
        .iter()
        .find(|info| info.index() == &index)
        .ok_or("enumeration did not map /dev/video0 to camera index 0")?;

    println!("device: {device}");
    println!("backend: Video4Linux");
    println!("device_index: {}", info.index());
    println!("device_name: {}", info.human_name());
    println!("device_description: {}", info.description());
    println!("device_misc: {:?}", info.misc());

    let requested =
        RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestResolution);
    let mut camera = Camera::with_backend(index, requested, ApiBackend::Video4Linux)?;
    let mut candidates = enumerate_candidates(&mut camera)?;
    candidates.sort_by_key(|candidate| {
        (
            Reverse(candidate.pixel_count().unwrap_or(u64::MAX)),
            Reverse(candidate.format.frame_rate()),
            candidate.format.format().to_string(),
        )
    });

    println!("candidate_count: {}", candidates.len());
    for (position, candidate) in candidates.iter().enumerate() {
        println!("candidate[{}]: {}", position + 1, describe(*candidate));
    }

    let mut stable = Vec::new();
    let mut last_rgb = None;
    for candidate in candidates.iter().copied() {
        match validate_candidate(&mut camera, candidate) {
            Ok(rgb) => {
                println!("stable: {} frames=30", describe(candidate));
                stable.push(candidate);
                if last_rgb.is_none() {
                    last_rgb = Some(rgb);
                }
            }
            Err(error) => println!("unstable: {} reason={error}", describe(candidate)),
        }
    }

    let selected = stable.first().copied().ok_or("no candidate was stable")?;
    let selected_rgb = last_rgb.ok_or("selected candidate produced no RGB frame")?;
    write_ppm(SAMPLE_PATH, selected.format, &selected_rgb)?;
    print_samples(selected.format, &selected_rgb)?;

    if camera.is_stream_open() {
        camera.stop_stream()?;
    }
    drop(camera);

    println!("selected: {}", describe(selected));
    println!("rgb_layout: tightly-packed interleaved R/G/B, no alpha, no row padding");
    println!("rgb_conversion: nokhwa RgbFormat decoder from the reported source format");
    println!("source_stride: not exposed by nokhwa Buffer; raw buffer length is checked");
    println!("source_channel_order: represented by source FourCC; lower-level order not exposed");
    println!("sample_image: {SAMPLE_PATH}");
    println!("release: stop_stream succeeded and camera was dropped");
    Ok(())
}

fn parse_device() -> Result<&'static str, Box<dyn Error>> {
    let mut args = env::args();
    let _program = args.next();
    let supplied = args.next().ok_or("usage: camera_probe /dev/video0")?;
    if args.next().is_some() || supplied != REQUIRED_DEVICE {
        return Err("camera_probe accepts exactly /dev/video0".into());
    }
    if !Path::new(REQUIRED_DEVICE).exists() {
        return Err("/dev/video0 does not exist".into());
    }
    Ok(REQUIRED_DEVICE)
}

fn index_for_device(device: &str) -> Result<CameraIndex, Box<dyn Error>> {
    let suffix = device
        .strip_prefix("/dev/video")
        .ok_or("device path is not a Linux video node")?;
    Ok(CameraIndex::Index(suffix.parse()?))
}

fn enumerate_candidates(camera: &mut Camera) -> Result<Vec<Candidate>, Box<dyn Error>> {
    let mut result = Vec::new();
    for format in camera.compatible_fourcc()? {
        for (resolution, frame_rates) in camera.compatible_list_by_resolution(format)? {
            for frame_rate in frame_rates {
                result.push(Candidate {
                    format: CameraFormat::new(resolution, format, frame_rate),
                });
            }
        }
    }
    result.sort_by_key(|candidate| candidate.format);
    result.dedup();
    if result.is_empty() {
        return Err("camera enumerated no modes".into());
    }
    Ok(result)
}

fn validate_candidate(
    camera: &mut Camera,
    candidate: Candidate,
) -> Result<Vec<u8>, Box<dyn Error>> {
    if camera.is_stream_open() {
        camera.stop_stream()?;
    }
    let applied = camera.set_camera_requset(RequestedFormat::with_formats(
        RequestedFormatType::Exact(candidate.format),
        &[candidate.format.format()],
    ))?;
    if applied != candidate.format {
        return Err(format!("camera applied {applied} instead of requested mode").into());
    }
    camera.open_stream()?;

    let expected = usize::try_from(candidate.pixel_count()?)?
        .checked_mul(3)
        .ok_or("RGB byte length overflow")?;
    let mut final_rgb = Vec::new();
    for frame_number in 1..=STABILITY_FRAMES {
        let frame = camera.frame()?;
        if frame.resolution() != candidate.format.resolution() {
            return Err(format!("frame {frame_number} resolution changed").into());
        }
        let source_len = frame.buffer().len();
        if source_len == 0 {
            return Err(format!("frame {frame_number} source buffer is empty").into());
        }
        let source_format = frame.source_frame_format();
        if source_format != candidate.format.format() {
            return Err(
                format!("frame {frame_number} source format changed to {source_format}").into(),
            );
        }
        let image = frame.decode_image::<RgbFormat>()?;
        if image.width() != candidate.format.width() || image.height() != candidate.format.height()
        {
            return Err(format!("frame {frame_number} decoded dimensions changed").into());
        }
        let rgb = image.into_raw();
        if rgb.len() != expected {
            return Err(format!(
                "frame {frame_number} RGB length {} != expected {expected}",
                rgb.len()
            )
            .into());
        }
        if frame_number == 1 || frame_number == STABILITY_FRAMES {
            println!(
                "frame_check: mode={} frame={} source_bytes={} rgb_bytes={}",
                describe(candidate),
                frame_number,
                source_len,
                rgb.len()
            );
        }
        final_rgb = rgb;
    }
    camera.stop_stream()?;
    Ok(final_rgb)
}

fn describe(candidate: Candidate) -> String {
    format!(
        "format={} width={} height={} fps={}",
        candidate.format.format(),
        candidate.format.width(),
        candidate.format.height(),
        candidate.format.frame_rate()
    )
}

fn write_ppm(path: &str, format: CameraFormat, rgb: &[u8]) -> Result<(), Box<dyn Error>> {
    let mut output = BufWriter::new(File::create(path)?);
    write!(output, "P6\n{} {}\n255\n", format.width(), format.height())?;
    output.write_all(rgb)?;
    output.flush()?;
    Ok(())
}

fn print_samples(format: CameraFormat, rgb: &[u8]) -> Result<(), Box<dyn Error>> {
    let points = [
        (0, 0),
        (format.width() / 2, format.height() / 2),
        (format.width() - 1, format.height() - 1),
    ];
    for (x, y) in points {
        let pixel = usize::try_from(
            u64::from(y)
                .checked_mul(u64::from(format.width()))
                .and_then(|row| row.checked_add(u64::from(x)))
                .ok_or("sample index overflow")?,
        )?;
        let offset = pixel.checked_mul(3).ok_or("sample byte offset overflow")?;
        let channels = rgb
            .get(offset..offset + 3)
            .ok_or("sample outside RGB buffer")?;
        println!(
            "rgb_sample: x={x} y={y} r={} g={} b={}",
            channels[0], channels[1], channels[2]
        );
    }
    Ok(())
}
