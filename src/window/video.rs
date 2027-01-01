use super::*;

impl Window {
    pub(super) fn start_recording(self: &Rc<Self>) {
        if self.finishing.get() || self.recording.borrow().is_some() {
            return;
        }
        let result = (|| -> anyhow::Result<Recording> {
            let session = self.session.borrow();
            let capture = &session
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("No camera is active"))?
                .capture;
            let sample = capture
                .latest()
                .ok_or_else(|| anyhow::anyhow!("Waiting for a camera frame"))?;
            let settings = self.settings.borrow();
            let target = FileTarget::new(&settings, Media::Video)?;
            Recording::start(
                &capture.feed,
                &sample,
                target,
                &settings.profile().recording,
                &self.recording_panel.inputs.borrow(),
            )
        })();
        match result {
            Ok(recording) => {
                let started = recording.started;
                *self.recording.borrow_mut() = Some(recording);
                self.timer.set_label("00:00");
                self.watch_recording(started);
            }
            Err(error) => self.toast(&format!("{} · {error:#}", tr("Could not record video"))),
        }
        self.update_recording_controls();
    }

    fn watch_recording(self: &Rc<Self>, started: std::time::Instant) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let Some(window) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let recording = window.recording.borrow();
            let Some(active) = recording
                .as_ref()
                .filter(|active| active.started == started)
            else {
                return glib::ControlFlow::Break;
            };
            if let Some(error) = active.error() {
                drop(recording);
                window.recording.borrow_mut().take();
                window.update_recording_controls();
                window.toast(&format!("{} · {error:#}", tr("Recording stopped")));
                return glib::ControlFlow::Break;
            }
            let seconds = active.started.elapsed().as_secs();
            window
                .timer
                .set_label(&format!("{:02}:{:02}", seconds / 60, seconds % 60));
            glib::ControlFlow::Continue
        });
    }

    pub(super) fn finish_recording(self: &Rc<Self>) {
        let Some(recording) = self.recording.borrow_mut().take() else {
            return;
        };
        self.finishing.set(true);
        self.update_recording_controls();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || recording.finish()).await;
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.finishing.set(false);
            window.update_recording_controls();
            if window.close_pending.replace(false)
                && matches!(result, Ok(Ok(_)))
                && let Some(owner) = window.owner.upgrade()
            {
                owner.close();
                return;
            }
            let message = match result {
                Ok(Ok(video)) => {
                    let name = video.path.file_name().unwrap_or_default().to_string_lossy();
                    if video.dropped == 0 {
                        format!("{} {name}", tr("Saved"))
                    } else {
                        format!(
                            "{} {name} · {}: {}",
                            tr("Saved"),
                            tr("dropped frames"),
                            video.dropped
                        )
                    }
                }
                Ok(Err(error)) => format!("{} · {error:#}", tr("Video could not be saved")),
                Err(_) => tr("Video could not be saved").into(),
            };
            window.toast(&message);
        });
    }

    pub(super) fn update_recording_controls(&self) {
        let recording = self.recording.borrow().is_some();
        let finishing = self.finishing.get();
        if recording {
            self.record.add_css_class("recording");
        } else {
            self.record.remove_css_class("recording");
        }
        self.record
            .set_sensitive(recording || (!finishing && !self.status.is_visible()));
        self.record.set_icon_name(if recording {
            "media-playback-stop-symbolic"
        } else {
            "media-record-symbolic"
        });
        self.record
            .update_property(&[gtk::accessible::Property::Label(tr(if recording {
                "Stop recording"
            } else {
                "Record video"
            }))]);
        self.record.set_tooltip_text(Some(tr(if recording {
            "Stop recording (Ctrl+R)"
        } else {
            "Start recording (Ctrl+R)"
        })));
        self.timer.set_visible(recording || finishing);
        if finishing {
            self.timer.set_label(tr("Saving…"));
        }
        self.profiles.set_sensitive(!recording && !finishing);
        self.sync_recording_panel();
        self.sync_shutter_panel();
        self.sync_profile_state();
        self.alternative.set_sensitive(!recording && !finishing);
        for row in [&self.camera, &self.size, &self.rate, &self.format] {
            let has_items = row
                .model()
                .is_some_and(|model| model.n_items() > u32::from(row == &self.camera));
            row.set_sensitive(!recording && !finishing && has_items);
        }
    }
}
