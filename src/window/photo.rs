use super::*;

impl Window {
    pub(super) fn photo(self: &Rc<Self>) {
        if self.photo_deadline.get().is_some() {
            self.cancel_delayed_photo();
            return;
        }
        if !self.take_photo.is_sensitive() || self.saving.get() {
            return;
        }
        let seconds = self.settings.borrow().photo_delay.seconds();
        if seconds == 0 {
            self.save_photo();
            return;
        }

        let deadline = Instant::now() + Duration::from_secs(seconds);
        self.photo_deadline.set(Some(deadline));
        self.photo_countdown.set_label(&seconds.to_string());
        self.photo_countdown.set_visible(true);
        self.take_photo
            .set_tooltip_text(Some(tr("Cancel delayed photo (Ctrl+S)")));
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let Some(window) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if window.photo_deadline.get() != Some(deadline) {
                return glib::ControlFlow::Break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                window.cancel_delayed_photo();
                window.save_photo();
                return glib::ControlFlow::Break;
            }
            window.photo_countdown.set_label(
                &(remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0)).to_string(),
            );
            glib::ControlFlow::Continue
        });
    }

    pub(super) fn cancel_delayed_photo(&self) {
        if self.photo_deadline.take().is_some() {
            self.photo_countdown.set_visible(false);
            self.take_photo
                .set_tooltip_text(Some(tr("Take photo (Ctrl+S)")));
        }
    }

    fn save_photo(self: &Rc<Self>) {
        if !self.take_photo.is_sensitive() || self.saving.get() {
            return;
        }
        let sample = self.session.borrow().as_ref().and_then(|session| {
            session
                .capture
                .frames
                .property::<Option<gst::Sample>>("last-sample")
        });
        let Some(sample) = sample else {
            self.toast(tr("Waiting for a camera frame"));
            return;
        };
        let (target, format) = {
            let settings = self.settings.borrow();
            (
                FileTarget::new(&settings, Media::Photo),
                settings.profile().photo_format,
            )
        };
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                self.toast(&format!("{} · {error:#}", tr("Photo could not be saved")));
                return;
            }
        };
        self.saving.set(true);
        self.take_photo.set_sensitive(false);
        let hold = self
            .owner
            .upgrade()
            .and_then(|window| window.application())
            .map(|app| app.hold());
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let _hold = hold;
            let result =
                gio::spawn_blocking(move || crate::output::save_photo(&sample, &target, format))
                    .await;
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.saving.set(false);
            window.take_photo.set_sensitive(!window.status.is_visible());
            let message = match result {
                Ok(Ok(path)) => format!(
                    "{} {}",
                    tr("Saved"),
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                Ok(Err(error)) => format!("{} · {error:#}", tr("Photo could not be saved")),
                Err(_) => tr("Photo could not be saved").into(),
            };
            window.toast(&message);
        });
    }
}
