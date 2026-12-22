use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

use anyhow::{Context, Result, anyhow};
use gst::prelude::*;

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
    feed: Feed,
    temp: Option<tempfile::NamedTempFile>,
    destination: PathBuf,
    stem: String,
}

pub struct SavedRecording {
    pub path: PathBuf,
    pub dropped: u64,
}

impl Recording {
    pub fn start(
        feed: &Feed,
        first: &gst::Sample,
        destination: &Path,
        stem: String,
    ) -> Result<Self> {
        fs::create_dir_all(destination).context("Cannot create the video folder")?;
        let temp = tempfile::NamedTempFile::with_prefix_in(".scopefield-", destination)?;
        let pipeline = gst::parse::launch(
            "appsrc name=input format=time is-live=true block=false max-buffers=6
            ! videoconvert ! video/x-raw,format=I420 ! vp8enc deadline=1 cpu-used=8 threads=4
            ! webmmux ! filesink name=output sync=false",
        )
        .context("Cannot create the video recorder")?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow!("Expected a video recording pipeline"))?;
        let source = pipeline
            .by_name("input")
            .and_downcast::<gst_app::AppSrc>()
            .context("Missing recorder input")?;
        source.set_caps(Some(
            &first
                .caps()
                .context("The camera frame has no format")?
                .to_owned(),
        ));
        pipeline
            .by_name("output")
            .context("Missing recorder output")?
            .set_property(
                "location",
                temp.path().to_str().context("Invalid video path")?,
            );
        let started = Instant::now();
        let recording = Self {
            started,
            pipeline,
            feed: feed.clone(),
            temp: Some(temp),
            destination: destination.into(),
            stem,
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
        let message = self
            .pipeline
            .bus()?
            .pop_filtered(&[gst::MessageType::Error])?;
        match message.view() {
            gst::MessageView::Error(error) => Some(anyhow!("{}", error.error())),
            _ => None,
        }
    }

    pub fn finish(mut self) -> Result<SavedRecording> {
        let stream = self
            .feed
            .detach()
            .context("The recorder is no longer active")?;
        if let Some(error) = self.error() {
            return Err(error);
        }
        stream.source.end_of_stream()?;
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
        let path = crate::output::persist_unique(
            self.temp.take().expect("recording has a temporary file"),
            &self.destination,
            &self.stem,
            "webm",
        )?;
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
    use crate::{camera::Camera, capture::Capture};

    #[test]
    fn records_playable_webm_while_photos_remain_available() {
        gst::init().unwrap();
        let camera = Camera::test();
        let capture = Capture::new(&camera, camera.modes().unwrap()[0], false).unwrap();
        capture.pipeline.set_state(gst::State::Playing).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let recording = Recording::start(
            &capture.feed,
            &capture.wait_for_frame(),
            dir.path(),
            "clip".into(),
        )
        .unwrap();
        let mut bytes = Vec::new();
        crate::capture::write_png(&capture.wait_for_frame(), &mut bytes).unwrap();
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
}
