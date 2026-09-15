//! Shared integration-test substitutes, small images, and temporary-file helpers.

use std::{
    fs, io,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use tokio::sync::{Notify, oneshot};

#[derive(Debug, Eq, PartialEq)]
pub struct SmallRgbImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn solid_rgb(width: u32, height: u32, color: [u8; 3]) -> SmallRgbImage {
    rgb_by_coordinate(width, height, |_, _| color)
}

pub fn rgb_by_coordinate(
    width: u32,
    height: u32,
    pixel: impl Fn(u32, u32) -> [u8; 3],
) -> SmallRgbImage {
    let capacity = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(3))
        .expect("test image dimensions overflow");
    let mut data = Vec::with_capacity(capacity);
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&pixel(x, y));
        }
    }
    SmallRgbImage {
        width,
        height,
        pixels: data,
    }
}

pub fn temp_directory() -> tempfile::TempDir {
    tempfile::tempdir().expect("create test temporary directory")
}

pub fn write_utf8(path: impl AsRef<Path>, contents: &str) -> io::Result<()> {
    fs::write(path, contents.as_bytes())
}

#[derive(Clone, Debug)]
pub struct ShutdownBarrier {
    reached: Arc<Notify>,
    release: Arc<Notify>,
}

impl ShutdownBarrier {
    pub fn new() -> Self {
        Self {
            reached: Arc::new(Notify::new()),
            release: Arc::new(Notify::new()),
        }
    }

    pub async fn checkpoint(&self) {
        self.reached.notify_one();
        self.release.notified().await;
    }

    pub async fn wait_until_reached(&self) {
        self.reached.notified().await;
    }

    pub fn release(&self) {
        self.release.notify_one();
    }
}

#[derive(Clone, Debug)]
pub struct DropProbe {
    drops: Arc<AtomicUsize>,
}

#[derive(Debug)]
pub struct DropProbeToken {
    drops: Arc<AtomicUsize>,
}

impl DropProbe {
    pub fn new() -> (Self, DropProbeToken) {
        let drops = Arc::new(AtomicUsize::new(0));
        (
            Self {
                drops: drops.clone(),
            },
            DropProbeToken { drops },
        )
    }

    pub fn drop_count(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }
}

impl Drop for DropProbeToken {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Debug)]
pub struct ManualShutdownCompletion<T> {
    sender: Mutex<Option<oneshot::Sender<T>>>,
}

impl<T> ManualShutdownCompletion<T> {
    pub fn complete(&self, value: T) {
        self.sender
            .lock()
            .expect("manual completion mutex poisoned")
            .take()
            .expect("manual completion already resolved")
            .send(value)
            .unwrap_or_else(|_| panic!("manual completion receiver closed"));
    }

    pub fn close(&self) {
        self.sender
            .lock()
            .expect("manual completion mutex poisoned")
            .take();
    }
}

pub fn manual_shutdown_completion<T>() -> (ManualShutdownCompletion<T>, oneshot::Receiver<T>) {
    let (sender, receiver) = oneshot::channel();
    (
        ManualShutdownCompletion {
            sender: Mutex::new(Some(sender)),
        },
        receiver,
    )
}
