use std::{collections::BTreeSet, fs, path::PathBuf};

use anyhow::{Context, Result};
use v4l::{Device, frameinterval::FrameIntervalEnum, framesize::FrameSizeEnum, video::Capture};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub id: String,
    pub label: String,
    pub device: Option<PathBuf>,
}

pub fn matching_index(cameras: &[Camera], wanted: Option<&str>) -> Option<usize> {
    let id = wanted.filter(|id| !id.is_empty())?;
    let mut matches = cameras
        .iter()
        .enumerate()
        .filter_map(|(index, camera)| (camera.id == id).then_some(index));
    let index = matches.next()?;
    matches.next().is_none().then_some(index)
}

impl Camera {
    pub fn title(&self) -> &str {
        self.label
            .rsplit_once(" (video")
            .map_or(&self.label, |(name, _)| name)
    }

    pub fn capture_path(&self) -> Option<&std::path::Path> {
        let path = self.device.as_deref()?;
        if self.id.starts_with("/dev/v4l/") {
            Some(std::path::Path::new(self.id.split('#').next()?))
        } else {
            Some(path)
        }
    }

    pub fn open_device(&self) -> Result<Device> {
        let path = self.capture_path().context("Missing camera path")?;
        let device = Device::with_path(path).context("Cannot open camera")?;
        let caps = device.query_caps()?;
        anyhow::ensure!(
            caps.card == self.title() && path.canonicalize().ok().as_ref() == self.device.as_ref(),
            "Camera changed"
        );
        if !self.id.starts_with("/dev/v4l/") {
            let node = path
                .file_name()
                .context("Invalid camera path")?
                .to_string_lossy();
            anyhow::ensure!(
                self.id == format!("{}:{node}#{}", caps.bus, caps.card),
                "Camera changed"
            );
        }
        Ok(device)
    }

    pub fn test() -> Self {
        Self {
            id: "test".into(),
            label: crate::i18n::tr("Test pattern").into(),
            device: None,
        }
    }

    pub fn discover() -> Vec<Self> {
        let paths = |dir| {
            fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .collect::<BTreeSet<_>>()
        };
        let links = paths("/dev/v4l/by-id")
            .into_iter()
            .chain(paths("/dev/v4l/by-path"))
            .filter_map(|link| Some((link.canonicalize().ok()?, link)))
            .collect::<Vec<_>>();

        paths("/dev")
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_prefix("video"))
                    .is_some_and(|index| index.parse::<u32>().is_ok())
            })
            .filter_map(|path| {
                let device = Device::with_path(&path).ok()?;
                let caps = device.query_caps().ok()?;
                let flags = v4l::capability::Flags::VIDEO_CAPTURE;
                if !caps.capabilities.contains(flags) {
                    return None;
                }
                let name = path.file_name()?.to_string_lossy();
                let id = links
                    .iter()
                    .find(|(target, _)| target == &path)
                    .map(|(_, link)| {
                        if link.starts_with("/dev/v4l/by-id") {
                            link.to_string_lossy().into_owned()
                        } else {
                            format!("{}#{}", link.display(), caps.card)
                        }
                    })
                    .unwrap_or_else(|| format!("{}:{name}#{}", caps.bus, caps.card));
                Some(Self {
                    id,
                    label: format!("{} ({name})", caps.card),
                    device: Some(path),
                })
            })
            .collect()
    }

    pub fn modes(&self) -> Result<Vec<Mode>> {
        if self.device.is_none() {
            return Ok([(640, 480), (1280, 720)]
                .into_iter()
                .flat_map(|size| {
                    [15, 30].map(move |fps| Mode {
                        size,
                        rate: Some((fps, 1)),
                        pixel: Pixel::Yuy2,
                    })
                })
                .collect());
        }
        let device = self.open_device()?;
        let mut modes = BTreeSet::new();
        for format in device
            .enum_formats()
            .context("Cannot read camera formats")?
        {
            let Some(pixel) = Pixel::from_fourcc(format.fourcc.repr) else {
                continue;
            };
            let Ok(sizes) = device.enum_framesizes(format.fourcc) else {
                continue;
            };
            for (width, height) in sizes
                .into_iter()
                .flat_map(|size| supported_sizes(size.size))
            {
                if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32
                {
                    continue;
                }
                let rates = device
                    .enum_frameintervals(format.fourcc, width, height)
                    .unwrap_or_default()
                    .into_iter()
                    .flat_map(|interval| match interval.interval {
                        FrameIntervalEnum::Discrete(interval) => vec![interval],
                        FrameIntervalEnum::Stepwise(range) => vec![range.min, range.max],
                    })
                    .filter_map(|interval| rate(interval.denominator, interval.numerator))
                    .map(Some)
                    .collect::<BTreeSet<_>>();
                let rates = if rates.is_empty() {
                    BTreeSet::from([None])
                } else {
                    rates
                };
                modes.extend(rates.into_iter().map(|rate| Mode {
                    size: (width, height),
                    rate,
                    pixel,
                }));
            }
        }
        Ok(modes.into_iter().collect())
    }
}

fn supported_sizes(size: FrameSizeEnum) -> Vec<(u32, u32)> {
    match size {
        FrameSizeEnum::Discrete(size) => vec![(size.width, size.height)],
        FrameSizeEnum::Stepwise(range) => {
            let min = (range.min_width, range.min_height);
            let max = (range.max_width, range.max_height);
            [
                min,
                (640, 480),
                (1280, 720),
                (1920, 1080),
                (3840, 2160),
                max,
            ]
            .into_iter()
            .filter(|&(w, h)| {
                (min.0..=max.0).contains(&w)
                    && (min.1..=max.1).contains(&h)
                    && (w - min.0).is_multiple_of(range.step_width.max(1))
                    && (h - min.1).is_multiple_of(range.step_height.max(1))
            })
            .collect()
        }
    }
}

pub type Rate = Option<(u32, u32)>;

fn rate(num: u32, den: u32) -> Option<(u32, u32)> {
    if num == 0 || den == 0 {
        return None;
    }
    let (mut a, mut b) = (num, den);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let (num, den) = (num / a, den / a);
    (num <= i32::MAX as u32 && den <= i32::MAX as u32).then_some((num, den))
}

pub fn rate_value(rate: Rate) -> f64 {
    rate.map_or(0., |(num, den)| f64::from(num) / f64::from(den))
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize, serde::Serialize,
)]
pub enum Pixel {
    Mjpeg,
    Yuy2,
    Uyvy,
    Nv12,
    Nv21,
    Rgb,
    Bgr,
    Gray8,
}

impl Pixel {
    fn from_fourcc(fourcc: [u8; 4]) -> Option<Self> {
        Some(match &fourcc {
            b"MJPG" | b"JPEG" => Self::Mjpeg,
            b"YUYV" => Self::Yuy2,
            b"UYVY" => Self::Uyvy,
            b"NV12" => Self::Nv12,
            b"NV21" => Self::Nv21,
            b"RGB3" => Self::Rgb,
            b"BGR3" => Self::Bgr,
            b"GREY" => Self::Gray8,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mjpeg => "MJPEG",
            Self::Yuy2 => "YUY2",
            Self::Uyvy => "UYVY",
            Self::Nv12 => "NV12",
            Self::Nv21 => "NV21",
            Self::Rgb => "RGB",
            Self::Bgr => "BGR",
            Self::Gray8 => "GRAY8",
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize, serde::Serialize,
)]
pub struct Mode {
    pub size: (u32, u32),
    pub rate: Rate,
    pub pixel: Pixel,
}

impl Mode {
    pub fn caps(self) -> gst::Caps {
        let mut caps = gst::Caps::builder(if self.pixel == Pixel::Mjpeg {
            "image/jpeg"
        } else {
            "video/x-raw"
        })
        .field("width", self.size.0 as i32)
        .field("height", self.size.1 as i32);
        if self.pixel != Pixel::Mjpeg {
            caps = caps.field("format", self.pixel.label());
        }
        if let Some((num, den)) = self.rate {
            caps = caps.field("framerate", gst::Fraction::new(num as i32, den as i32));
        }
        caps.build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_unique_explicit_camera_match_can_start_capture() {
        let mut other = Camera::test();
        other.id = "different-camera".into();
        let mut cameras = vec![other];
        assert_eq!(matching_index(&cameras, None), None);
        assert_eq!(matching_index(&cameras, Some("test")), None);
        cameras.push(Camera::test());
        assert_eq!(matching_index(&cameras, Some("test")), Some(1));
        cameras.reverse();
        assert_eq!(matching_index(&cameras, Some("test")), Some(0));
        cameras.push(Camera::test());
        assert_eq!(matching_index(&cameras, Some("test")), None);
    }

    #[test]
    fn stepwise_sizes_respect_both_axes() {
        let sizes = supported_sizes(FrameSizeEnum::Stepwise(v4l::framesize::Stepwise {
            min_width: 320,
            max_width: 1281,
            step_width: 16,
            min_height: 240,
            max_height: 720,
            step_height: 16,
        }));
        assert_eq!(sizes, [(320, 240), (640, 480), (1280, 720)]);
    }

    #[test]
    fn fractional_rates_are_reduced_without_rounding() {
        assert_eq!(rate(60_000, 2_002), Some((30_000, 1_001)));
        assert_eq!(rate(30, 0), None);
    }
}
