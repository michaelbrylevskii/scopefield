use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

use anyhow::{Context, Result, anyhow};
use gst::prelude::*;

use crate::output::FileTarget;
use options::{Options, VideoCodec};

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<Option<Stream>>>);

impl Feed {
    pub fn push(&self, sample: &gst::Sample) {
        if let Some(stream) = self.0.lock().expect("recording feed").as_mut() {
            stream.push(sample);
        }
    }

    fn attach(&self, stream: Stream) {
        *self.0.lock().expect("recording feed") = Some(stream);
    }

    fn detach(&self) -> Option<Stream> {
        self.0.lock().expect("recording feed").take()
    }
}

struct Stream {
    source: gst_app::AppSrc,
    first_pts: Option<gst::ClockTime>,
    started: Instant,
    dropped: u64,
}

impl Stream {
    fn push(&mut self, sample: &gst::Sample) {
        if self.source.current_level_buffers() >= 6 {
            self.dropped += 1;
            return;
        }
        let Some(frame) = sample.buffer() else {
            return;
        };
        let pts = match frame.pts() {
            Some(pts) => pts.saturating_sub(*self.first_pts.get_or_insert(pts)),
            None => gst::ClockTime::from_nseconds(self.started.elapsed().as_nanos() as u64),
        };
        let mut buffer = frame.copy();
        let writable = buffer.get_mut().expect("the copied buffer is writable");
        writable.set_pts(pts);
        writable.set_dts(None);
        if self.source.push_buffer(buffer).is_err() {
            self.dropped += 1;
        }
    }
}

pub struct Recording {
    pub started: Instant,
    pipeline: gst::Pipeline,
    audio_source: Option<gst::Element>,
    feed: Feed,
    temp: Option<tempfile::NamedTempFile>,
    target: FileTarget,
}

pub struct SavedRecording {
    pub path: PathBuf,
    pub dropped: u64,
}

impl Recording {
    pub fn start(
        feed: &Feed,
        first: &gst::Sample,
        target: FileTarget,
        options: &Options,
        inputs: &audio::Inputs,
    ) -> Result<Self> {
        options.validate()?;
        let encoder = options.video.encoder().context("Missing video encoder")?;
        let caps = first.caps().context("The camera frame has no format")?;
        let mut padding = String::new();
        if matches!(options.video, VideoCodec::H264 | VideoCodec::H265) {
            let info = gst_video::VideoInfo::from_caps(caps)?;
            let right = (info.width() % 2) as i32;
            let bottom = (info.height() % 2) as i32;
            if right + bottom > 0 {
                padding = format!("videobox right={} bottom={} ! ", -right, -bottom);
            }
        }
        let pipeline = gst::parse::launch(&format!(
            "appsrc name=input format=time is-live=true block=false max-buffers=6
            ! videoconvert ! video/x-raw,format=I420 ! {padding}{encoder} ! queue ! mux.video_0
            {} name=mux ! filesink name=output sync=false",
            options.container.mux()
        ))
        .context("Cannot create the video recorder")?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow!("Expected a video recording pipeline"))?;
        let source = pipeline
            .by_name("input")
            .and_downcast::<gst_app::AppSrc>()
            .context("Missing recorder input")?;
        source.set_caps(Some(&caps.to_owned()));
        let audio_source = options
            .audio
            .map(|codec| -> Result<_> {
                let source = inputs.source(&options.input)?;
                let encoder = codec.encoder().context("Missing audio encoder")?;
                let chain = gst::parse::bin_from_description(
                    &format!(
                        "audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=(int)[1,2]
                        ! {encoder} ! queue"
                    ),
                    true,
                )?;
                pipeline.add_many([&source, chain.upcast_ref()])?;
                source.link(&chain)?;
                chain
                    .static_pad("src")
                    .context("Missing encoded audio output")?
                    .link(
                        &pipeline
                            .by_name("mux")
                            .context("Missing muxer")?
                            .request_pad_simple("audio_%u")
                            .context("Missing muxer audio input")?,
                    )?;
                Ok(source)
            })
            .transpose()?;
        let temp = target.create_temp()?;
        pipeline
            .by_name("output")
            .context("Missing recorder output")?
            .set_property(
                "location",
                temp.path().to_str().context("Invalid video path")?,
            );
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        let started = Instant::now();
        let recording = Self {
            started,
            pipeline,
            audio_source,
            feed: feed.clone(),
            temp: Some(temp),
            target,
        };
        recording.pipeline.set_state(gst::State::Playing)?;
        let mut stream = Stream {
            source,
            first_pts: None,
            started,
            dropped: 0,
        };
        stream.push(first);
        feed.attach(stream);
        Ok(recording)
    }

    pub fn error(&self) -> Option<anyhow::Error> {
        let bus = self.pipeline.bus()?;
        while let Some(message) =
            bus.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Latency])
        {
            match message.view() {
                gst::MessageView::Error(error) => return Some(anyhow!("{}", error.error())),
                gst::MessageView::Latency(_) => {
                    let _ = self.pipeline.recalculate_latency();
                }
                _ => unreachable!(),
            }
        }
        None
    }

    pub fn finish(mut self) -> Result<SavedRecording> {
        if self.audio_source.is_some() {
            // The source can discard EOS if it is still starting.
            let (result, state, _) = self.pipeline.state(gst::ClockTime::from_seconds(3));
            if let Some(error) = self.error() {
                return Err(error);
            }
            result?;
            anyhow::ensure!(
                state == gst::State::Playing,
                "{}",
                crate::i18n::tr("The audio recorder did not start")
            );
        }
        let stream = self
            .feed
            .detach()
            .context("The recorder is no longer active")?;
        if let Some(error) = self.error() {
            return Err(error);
        }
        stream.source.end_of_stream()?;
        if let Some(source) = &self.audio_source {
            anyhow::ensure!(
                source.send_event(gst::event::Eos::new()),
                "Cannot finish the audio stream"
            );
        }
        let message = self
            .pipeline
            .bus()
            .context("Missing recorder bus")?
            .timed_pop_filtered(
                gst::ClockTime::from_seconds(20),
                &[gst::MessageType::Error, gst::MessageType::Eos],
            )
            .context("The video recorder timed out while saving")?;
        if let gst::MessageView::Error(error) = message.view() {
            return Err(anyhow!("{}", error.error()));
        }
        self.pipeline.set_state(gst::State::Null)?;
        let path = self
            .target
            .commit(self.temp.take().expect("recording has a temporary file"))?;
        Ok(SavedRecording {
            path,
            dropped: stream.dropped,
        })
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.feed.detach();
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::Camera, capture::Capture, output::Media, settings::Settings};
    use options::{AudioCodec, AudioInput, Container};

    #[test]
    fn records_playable_webm_while_photos_remain_available() {
        gst::init().unwrap();
        let camera = Camera::test();
        let capture = Capture::new(&camera, camera.modes().unwrap()[0], false).unwrap();
        capture.pipeline.set_state(gst::State::Playing).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            videos: Some(dir.path().into()),
            ..Default::default()
        };
        let target = FileTarget::new(&settings, Media::Video).unwrap();
        let recording = Recording::start(
            &capture.feed,
            &capture.wait_for_frame(),
            target,
            &settings.profile().recording,
            &audio::Inputs::new(true),
        )
        .unwrap();
        let mut bytes = Vec::new();
        crate::capture::write_photo(
            &capture.wait_for_frame(),
            crate::settings::PhotoFormat::Png,
            &mut bytes,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        let video = recording.finish().unwrap();
        assert_eq!(video.dropped, 0);
        assert!(!bytes.is_empty());

        let playback = gst::parse::launch(
            "filesrc name=input ! matroskademux ! vp8dec ! appsink name=frames sync=false",
        )
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
        playback
            .by_name("input")
            .unwrap()
            .set_property("location", video.path.to_str().unwrap());
        let frames = playback
            .by_name("frames")
            .and_downcast::<gst_app::AppSink>()
            .unwrap();
        playback.set_state(gst::State::Playing).unwrap();
        let first = frames.try_pull_sample(gst::ClockTime::from_seconds(5));
        let second = frames.try_pull_sample(gst::ClockTime::from_seconds(5));
        playback.set_state(gst::State::Null).unwrap();
        assert!(
            first.is_some() && second.is_some(),
            "video should contain multiple decodable frames"
        );
    }

    #[test]
    fn records_selected_codecs_and_muxes_audio_with_video() {
        gst::init().unwrap();
        let camera = Camera::test();
        let mut mode = camera.modes().unwrap()[0];
        if gst::ElementFactory::find("videobox").is_some() {
            mode.size = (321, 241);
        }
        let capture = Capture::new(&camera, mode, false).unwrap();
        capture.pipeline.set_state(gst::State::Playing).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings {
            videos: Some(dir.path().into()),
            ..Default::default()
        };
        let mut inputs = audio::Inputs::new(true);
        inputs.refresh();
        let input = inputs.choices()[1].0.clone();

        for (container, video, audio, extension, demux, video_caps, audio_caps) in [
            (
                Container::WebM,
                VideoCodec::Vp8,
                AudioCodec::Opus,
                "webm",
                "matroskademux",
                "video/x-vp8",
                "audio/x-opus",
            ),
            (
                Container::WebM,
                VideoCodec::Vp9,
                AudioCodec::Vorbis,
                "webm",
                "matroskademux",
                "video/x-vp9",
                "audio/x-vorbis",
            ),
            (
                Container::Matroska,
                VideoCodec::H264,
                AudioCodec::Flac,
                "mkv",
                "matroskademux",
                "video/x-h264",
                "audio/x-flac",
            ),
            (
                Container::Mp4,
                VideoCodec::H264,
                AudioCodec::Aac,
                "mp4",
                "qtdemux",
                "video/x-h264",
                "audio/mpeg",
            ),
            (
                Container::Matroska,
                VideoCodec::H265,
                AudioCodec::Opus,
                "mkv",
                "matroskademux",
                "video/x-h265",
                "audio/x-opus",
            ),
            (
                Container::Mp4,
                VideoCodec::H265,
                AudioCodec::Aac,
                "mp4",
                "qtdemux",
                "video/x-h265",
                "audio/mpeg",
            ),
        ] {
            let options = Options {
                container,
                video,
                audio: Some(audio),
                input: input.clone(),
            };
            if options.validate().is_err() {
                continue;
            }
            settings.profile_mut().recording = options.clone();
            let recording = Recording::start(
                &capture.feed,
                &capture.wait_for_frame(),
                FileTarget::new(&settings, Media::Video).unwrap(),
                &options,
                &inputs,
            )
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(350));
            let saved = recording
                .finish()
                .unwrap_or_else(|error| panic!("{options:?}: {error:#}"));
            assert_eq!(saved.path.extension().unwrap(), extension);
            let playback = gst::parse::launch(&format!(
                "filesrc name=file ! {demux} name=demux
                demux.video_0 ! queue ! appsink name=video sync=false
                demux.audio_0 ! queue ! appsink name=audio sync=false"
            ))
            .unwrap()
            .downcast::<gst::Pipeline>()
            .unwrap();
            playback
                .by_name("file")
                .unwrap()
                .set_property("location", saved.path.to_str().unwrap());
            playback.set_state(gst::State::Playing).unwrap();
            let sample = |name, media| {
                let sink = playback
                    .by_name(name)
                    .and_downcast::<gst_app::AppSink>()
                    .unwrap();
                loop {
                    let sample = sink
                        .try_pull_sample(gst::ClockTime::from_seconds(3))
                        .unwrap_or_else(|| panic!("Missing {name} in {options:?}"));
                    let caps = sample.caps().unwrap().structure(0).unwrap();
                    assert_eq!(caps.name(), media);
                    if name == "video" {
                        let encoded_size = |size: u32| {
                            if matches!(video, VideoCodec::H264 | VideoCodec::H265) {
                                size.next_multiple_of(2) as i32
                            } else {
                                size as i32
                            }
                        };
                        assert_eq!(caps.get::<i32>("width").unwrap(), encoded_size(mode.size.0));
                        assert_eq!(
                            caps.get::<i32>("height").unwrap(),
                            encoded_size(mode.size.1)
                        );
                        if video == VideoCodec::H265 {
                            assert_eq!(caps.get::<&str>("stream-format").unwrap(), "hvc1");
                        }
                    }
                    let buffer = sample.buffer().unwrap();
                    if !buffer.flags().contains(gst::BufferFlags::HEADER)
                        && let Some(pts) = buffer.pts()
                    {
                        break pts;
                    }
                }
            };
            let video_pts = sample("video", video_caps);
            let audio_pts = sample("audio", audio_caps);
            playback.set_state(gst::State::Null).unwrap();
            assert!(
                video_pts.mseconds().abs_diff(audio_pts.mseconds()) < 150,
                "{options:?}"
            );
        }
    }

    #[test]
    fn unavailable_recording_choices_are_preserved_until_changed() {
        gst::init().unwrap();
        let mut options = Options {
            container: Container::WebM,
            video: VideoCodec::H264,
            audio: Some(AudioCodec::Aac),
            input: AudioInput::Device("disconnected-mic".into()),
        };
        assert!(options.validate().is_err());
        options.select_container(Container::WebM);
        assert_eq!(options.video, VideoCodec::Vp8);
        assert_eq!(
            options.audio,
            Container::WebM
                .audio_codecs()
                .next()
                .or(Some(AudioCodec::Opus))
        );
        assert_eq!(options.input, AudioInput::Device("disconnected-mic".into()));
        let mut inputs = audio::Inputs::new(true);
        inputs.refresh();
        assert!(inputs.source(&options.input).is_err());
    }

    #[test]
    fn immediately_stopping_an_audio_recording_finalizes_the_file() {
        gst::init().unwrap();
        if AudioCodec::Opus.encoder().is_none() {
            return;
        }
        let camera = Camera::test();
        let capture = Capture::new(&camera, camera.modes().unwrap()[0], false).unwrap();
        capture.pipeline.set_state(gst::State::Playing).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings {
            videos: Some(dir.path().into()),
            ..Default::default()
        };
        settings.profile_mut().recording.audio = Some(AudioCodec::Opus);
        let mut inputs = audio::Inputs::new(true);
        inputs.refresh();
        let video = Recording::start(
            &capture.feed,
            &capture.wait_for_frame(),
            FileTarget::new(&settings, Media::Video).unwrap(),
            &settings.profile().recording,
            &inputs,
        )
        .unwrap()
        .finish()
        .unwrap();
        assert!(std::fs::metadata(video.path).unwrap().len() > 0);
    }
}
pub mod audio;
pub mod options;
