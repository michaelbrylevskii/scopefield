use anyhow::{Context, Result};
use gst::prelude::*;
use gst_video::prelude::*;

use crate::{
    camera::{Camera, Mode, Pixel},
    settings::PhotoFormat,
};

pub struct Capture {
    pub pipeline: gst::Pipeline,
    pub frames: gst_app::AppSink,
    pub feed: crate::recording::Feed,
}

impl Capture {
    pub fn new(camera: &Camera, mode: Mode, preview: bool) -> Result<Self> {
        let source = if camera.device.is_some() {
            "v4l2src name=source"
        } else {
            "videotestsrc name=source is-live=true"
        };
        let decode = if mode.pixel == Pixel::Mjpeg {
            "! jpegdec"
        } else {
            ""
        };
        let preview_branch = if preview && gst::ElementFactory::find("gtk4paintablesink").is_some()
        {
            "stream. ! queue max-size-buffers=2 leaky=downstream ! videoconvert ! gtk4paintablesink name=preview sync=false"
        } else {
            ""
        };
        let pipeline = gst::parse::launch(&format!(
            "{source} ! capsfilter name=mode {decode} ! tee name=stream
            {preview_branch}
            stream. ! queue max-size-buffers=1 leaky=downstream ! videoconvert ! video/x-raw,format=RGB
                ! appsink name=frames max-buffers=1 drop=true sync=false"
        ))
        .context("Cannot create the camera pipeline")?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("Expected a camera pipeline"))?;
        if let Some(path) = camera.capture_path() {
            let path = path.to_str().context("Invalid camera device path")?;
            pipeline
                .by_name("source")
                .context("Missing camera source")?
                .set_property("device", path);
        }
        pipeline
            .by_name("mode")
            .context("Missing camera mode filter")?
            .set_property("caps", mode.caps());
        let frames = pipeline
            .by_name("frames")
            .and_downcast::<gst_app::AppSink>()
            .context("Missing frame sink")?;
        let feed = crate::recording::Feed::default();
        let recording_feed = feed.clone();
        frames.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    recording_feed.push(&sample);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        Ok(Self {
            pipeline,
            frames,
            feed,
        })
    }

    pub fn latest(&self) -> Option<gst::Sample> {
        self.frames.property("last-sample")
    }

    #[cfg(test)]
    pub fn wait_for_frame(&self) -> gst::Sample {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(sample) = self.latest() {
                return sample;
            }
            assert!(std::time::Instant::now() < until, "no test frames");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    pub fn paintable(&self) -> Option<gtk::gdk::Paintable> {
        Some(self.pipeline.by_name("preview")?.property("paintable"))
    }
}

pub fn preview_texture(sample: &gst::Sample) -> Result<gtk::gdk::MemoryTexture> {
    let caps = sample.caps().context("The camera frame has no format")?;
    let info = gst_video::VideoInfo::from_caps(caps)?;
    anyhow::ensure!(info.format() == gst_video::VideoFormat::Rgb, "Expected RGB");
    let buffer = sample.buffer().context("The camera frame is empty")?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)?;
    let stride = usize::try_from(frame.plane_stride()[0])?;
    let pixels = frame.plane_data(0)?;
    anyhow::ensure!(
        stride >= info.width() as usize * 3 && pixels.len() / stride >= info.height() as usize,
        "Invalid frame layout"
    );
    Ok(gtk::gdk::MemoryTexture::new(
        i32::try_from(info.width())?,
        i32::try_from(info.height())?,
        gtk::gdk::MemoryFormat::R8g8b8,
        &gtk::glib::Bytes::from(pixels),
        stride,
    ))
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

pub fn write_photo(
    sample: &gst::Sample,
    format: PhotoFormat,
    mut destination: impl std::io::Write,
) -> Result<()> {
    let caps = sample.caps().context("The camera frame has no format")?;
    let info = gst_video::VideoInfo::from_caps(caps)?;
    anyhow::ensure!(info.format() == gst_video::VideoFormat::Rgb, "Expected RGB");
    let buffer = sample.buffer().context("The camera frame is empty")?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)?;
    let plane = frame.plane_data(0)?;
    let rowstride = frame.plane_stride()[0];
    let stride = usize::try_from(rowstride)?;
    let row_bytes = info.width() as usize * 3;
    anyhow::ensure!(
        stride >= row_bytes && plane.len() / stride >= info.height() as usize,
        "Invalid frame layout"
    );
    match format {
        PhotoFormat::Png => {
            let mut encoder = png::Encoder::new(destination, info.width(), info.height());
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            let mut stream = writer.stream_writer()?;
            use std::io::Write;
            for row in plane.chunks_exact(stride).take(info.height() as usize) {
                stream.write_all(&row[..row_bytes])?;
            }
            stream.finish()?;
            writer.finish()?;
        }
        PhotoFormat::Jpeg => {
            use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
            let pixels = gtk::glib::Bytes::from(plane);
            let image = Pixbuf::from_bytes(
                &pixels,
                Colorspace::Rgb,
                false,
                8,
                i32::try_from(info.width())?,
                i32::try_from(info.height())?,
                rowstride,
            );
            destination.write_all(&image.save_to_bufferv("jpeg", &[("quality", "90")])?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_live_video_as_a_png_at_capture_size() {
        gst::init().unwrap();
        let camera = Camera::test();
        let mut mode = camera.modes().unwrap()[0];
        mode.size = (321, 241); // RGB rows require padding at this width.
        let capture = Capture::new(&camera, mode, false).unwrap();
        capture.pipeline.set_state(gst::State::Playing).unwrap();
        let sample = capture.wait_for_frame();
        let mut bytes = Vec::new();
        write_photo(&sample, PhotoFormat::Png, &mut bytes).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let image = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((image.width, image.height), mode.size);
        assert!(pixels.iter().any(|&pixel| pixel > 0));
    }

    #[test]
    fn saves_a_full_resolution_jpeg_with_the_profile_extension() {
        use crate::output::{FileTarget, Media, save_photo};
        use crate::settings::Settings;
        use gtk::gdk_pixbuf::Pixbuf;

        gst::init().unwrap();
        let camera = Camera::test();
        let mut mode = camera.modes().unwrap()[0];
        mode.size = (321, 241);
        let capture = Capture::new(&camera, mode, false).unwrap();
        capture.pipeline.set_state(gst::State::Playing).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let mut settings = Settings {
            photos: Some(directory.path().into()),
            ..Default::default()
        };
        settings.profile_mut().photo_format = PhotoFormat::Jpeg;
        let target = FileTarget::new(&settings, Media::Photo).unwrap();
        let path = save_photo(&capture.wait_for_frame(), &target, PhotoFormat::Jpeg).unwrap();
        assert_eq!(path.extension().unwrap(), "jpg");
        assert!(std::fs::read(&path).unwrap().starts_with(&[0xff, 0xd8]));
        let image = Pixbuf::from_file(&path).unwrap();
        assert_eq!((image.width() as u32, image.height() as u32), mode.size);
    }
}
