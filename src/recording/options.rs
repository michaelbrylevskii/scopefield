use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Options {
    pub container: Container,
    pub video: VideoCodec,
    pub audio: Option<AudioCodec>,
    pub input: AudioInput,
}

impl Options {
    pub fn select_container(&mut self, container: Container) {
        self.container = container;
        if !container.video_codecs().any(|codec| codec == self.video)
            && let Some(codec) = container.video_codecs().next()
        {
            self.video = codec;
        }
        if self
            .audio
            .is_some_and(|audio| !container.audio_codecs().any(|codec| codec == audio))
        {
            self.audio = container
                .audio_codecs()
                .next()
                .or_else(|| container.supported_audio().first().copied());
        }
    }

    pub fn validate(&self) -> Result<()> {
        use crate::i18n::tr;
        ensure!(
            self.container.available(),
            "{} · {}",
            tr("Unavailable container"),
            self.container.label()
        );
        ensure!(
            self.container
                .video_codecs()
                .any(|codec| codec == self.video),
            "{} · {}",
            tr("Unavailable video codec"),
            self.video.label()
        );
        if let Some(audio) = self.audio {
            ensure!(
                self.container.audio_codecs().any(|codec| codec == audio),
                "{} · {}",
                tr("Unavailable audio codec"),
                audio.label()
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Container {
    #[default]
    WebM,
    Matroska,
    Mp4,
}

impl Container {
    pub const ALL: [Self; 3] = [Self::WebM, Self::Matroska, Self::Mp4];

    pub fn label(self) -> &'static str {
        match self {
            Self::WebM => "WebM",
            Self::Matroska => "Matroska (MKV)",
            Self::Mp4 => "MP4",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::WebM => "webm",
            Self::Matroska => "mkv",
            Self::Mp4 => "mp4",
        }
    }

    pub fn mux(self) -> &'static str {
        match self {
            Self::WebM => "webmmux",
            Self::Matroska => "matroskamux",
            Self::Mp4 => "mp4mux",
        }
    }

    pub fn available(self) -> bool {
        has_element(self.mux()) && self.video_codecs().next().is_some()
    }

    pub fn video_codecs(self) -> impl Iterator<Item = VideoCodec> {
        use VideoCodec::*;
        let codecs: &[_] = match self {
            Self::WebM => &[Vp8, Vp9],
            Self::Matroska => &[Vp8, Vp9, H264, H265],
            Self::Mp4 => &[H264, H265],
        };
        codecs
            .iter()
            .copied()
            .filter(|codec| codec.encoder().is_some())
    }

    pub fn audio_codecs(self) -> impl Iterator<Item = AudioCodec> {
        self.supported_audio()
            .iter()
            .copied()
            .filter(|codec| codec.encoder().is_some())
    }

    fn supported_audio(self) -> &'static [AudioCodec] {
        use AudioCodec::*;
        match self {
            Self::WebM => &[Opus, Vorbis],
            Self::Matroska => &[Opus, Vorbis, Aac, Flac],
            Self::Mp4 => &[Aac],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum VideoCodec {
    #[default]
    Vp8,
    Vp9,
    H264,
    H265,
}

impl VideoCodec {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
            Self::H264 => "H.264",
            Self::H265 => "H.265 (HEVC)",
        }
    }

    pub fn encoder(self) -> Option<&'static str> {
        let encoder = match self {
            Self::Vp8 if has_element("vp8enc") => "vp8enc deadline=1 cpu-used=8 threads=4",
            Self::Vp9 if has_element("vp9enc") => "vp9enc deadline=1 cpu-used=8 threads=4",
            Self::H264 if has_element("x264enc") => {
                "x264enc speed-preset=veryfast tune=zerolatency ! video/x-h264,stream-format=avc"
            }
            Self::H264 if has_element("openh264enc") && has_element("h264parse") => {
                "openh264enc bitrate=2048000 ! h264parse ! video/x-h264,stream-format=avc"
            }
            Self::H265 if has_element("x265enc") && has_element("h265parse") => {
                "x265enc speed-preset=ultrafast tune=zerolatency option-string=pools=none:frame-threads=2
                ! h265parse ! video/x-h265,stream-format=hvc1,alignment=au"
            }
            _ => return None,
        };
        Some(encoder)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum AudioCodec {
    Opus,
    Vorbis,
    Aac,
    Flac,
}

impl AudioCodec {
    pub fn label(self) -> &'static str {
        match self {
            Self::Opus => "Opus",
            Self::Vorbis => "Vorbis",
            Self::Aac => "AAC",
            Self::Flac => "FLAC",
        }
    }

    pub fn encoder(self) -> Option<&'static str> {
        let encoder = match self {
            Self::Opus if has_element("opusenc") => "opusenc",
            Self::Vorbis if has_element("vorbisenc") => "vorbisenc",
            Self::Aac if has_element("avenc_aac") => "avenc_aac",
            Self::Aac if has_element("voaacenc") => "voaacenc",
            Self::Flac if has_element("flacenc") => "flacenc",
            _ => return None,
        };
        Some(encoder)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum AudioInput {
    #[default]
    System,
    Device(String),
}

fn has_element(name: &str) -> bool {
    gst::ElementFactory::find(name).is_some()
}
