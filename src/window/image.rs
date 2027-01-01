use super::*;
use crate::controls::{self, Kind};
use v4l::Device;

impl Window {
    pub(super) fn open_image_controls(self: &Rc<Self>) {
        let Some(camera) = self.selected_camera(&self.selection.borrow()) else {
            return;
        };
        if camera.device.is_none() {
            return;
        }
        let Ok(device) = camera.open_device() else {
            self.toast(tr("Camera settings unavailable"));
            return;
        };
        let mut changes = controls::Adjustments::new(device);
        let profile = self.settings.borrow().profile().clone();
        if profile.camera.as_deref() == Some(&camera.id) && !changes.apply(&profile.controls) {
            self.toast(tr("Some camera adjustments could not be restored"));
        }
        self.render_controls(changes.device());
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.adjustments = Some(changes);
        }
    }

    pub(super) fn confirm_reset_image(self: &Rc<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let Some(frames) = self
            .session
            .borrow()
            .as_ref()
            .map(|session| session.capture.frames.clone())
        else {
            return;
        };
        let dialog = adw::AlertDialog::builder()
            .heading(tr("Reset image settings?"))
            .body(tr(
                "Use the camera’s default image settings. Save the profile to keep them.",
            ))
            .close_response("cancel")
            .build();
        dialog.add_response("cancel", tr("Cancel"));
        dialog.add_response("reset", tr("Reset"));
        dialog.set_response_appearance("reset", adw::ResponseAppearance::Suggested);
        let weak = Rc::downgrade(self);
        dialog.connect_response(Some("reset"), move |_, _| {
            let Some(window) = weak.upgrade() else { return };
            let result = window
                .session
                .borrow_mut()
                .as_mut()
                .filter(|session| session.capture.frames == frames)
                .and_then(|session| session.adjustments.as_mut())
                .map(controls::Adjustments::reset);
            if let Some((values, complete)) = result {
                window.edit_profile(|profile| profile.controls = values);
                if !complete {
                    window.toast(tr("Some settings could not be reset"));
                }
                window.refresh_controls();
            }
        });
        dialog.present(Some(&owner));
    }

    fn refresh_controls(self: &Rc<Self>) {
        if let Some(changes) = self
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.adjustments.as_ref())
        {
            self.render_controls(changes.device());
        }
    }

    pub(super) fn clear_image_controls(&self) {
        for row in self.control_rows.take() {
            self.image_controls.remove(&row);
        }
        self.image_controls.set_visible(false);
    }

    fn render_controls(self: &Rc<Self>, device: &Device) {
        self.clear_image_controls();
        let rows = controls::list(device)
            .into_iter()
            .filter_map(|control| {
                let value = control.read(device)?;
                let id = control.id;
                let title = tr(control.title);
                let weak = Rc::downgrade(self);
                let row: gtk::Widget = match control.kind {
                    Kind::Toggle => {
                        let row = adw::SwitchRow::builder()
                            .title(title)
                            .active(value != 0)
                            .build();
                        row.connect_active_notify(move |row| {
                            if let Some(window) = weak.upgrade() {
                                window.change_control(id, i64::from(row.is_active()), true);
                            }
                        });
                        row.upcast()
                    }
                    Kind::Menu(_) => {
                        let index = control
                            .choices
                            .iter()
                            .position(|(index, _)| *index == value);
                        let list = gtk::StringList::new(
                            &control
                                .choices
                                .iter()
                                .map(|(_, title)| tr(title))
                                .collect::<Vec<_>>(),
                        );
                        let row = adw::ComboRow::builder()
                            .title(title)
                            .model(&list)
                            .selected(
                                index.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32),
                            )
                            .build();
                        row.connect_selected_notify(move |row| {
                            if let Some(window) = weak.upgrade()
                                && let Some((value, _)) =
                                    control.choices.get(row.selected() as usize)
                            {
                                window.change_control(id, *value, true);
                            }
                        });
                        row.upcast()
                    }
                    Kind::Integer => {
                        let adjustment = gtk::Adjustment::new(
                            value as f64,
                            control.min as f64,
                            control.max as f64,
                            control.step as f64,
                            10. * control.step as f64,
                            0.,
                        );
                        let row = adw::SpinRow::builder()
                            .title(title)
                            .adjustment(&adjustment)
                            .snap_to_ticks(true)
                            .build();
                        if id == v4l::v4l_sys::V4L2_CID_EXPOSURE_ABSOLUTE {
                            row.set_subtitle(tr("Units of 100 µs"));
                        }
                        row.connect_value_notify(move |row| {
                            if let Some(window) = weak.upgrade() {
                                window.change_control(id, row.value().round() as i64, false);
                            }
                        });
                        row.upcast()
                    }
                };
                row.set_sensitive(control.writable);
                self.image_controls.add(&row);
                Some(row)
            })
            .collect::<Vec<_>>();
        self.image_controls.set_visible(!rows.is_empty());
        self.control_rows.replace(rows);
    }

    fn change_control(self: &Rc<Self>, id: u32, value: i64, refresh: bool) {
        let result = {
            let mut session = self.session.borrow_mut();
            let Some(changes) = session
                .as_mut()
                .and_then(|session| session.adjustments.as_mut())
            else {
                return;
            };
            let settings = self.settings.borrow();
            changes.change_with_dependencies(id, value, &settings.profile().controls)
        };
        match result {
            Ok((value, complete)) => {
                if !complete {
                    self.toast(tr("Some camera adjustments could not be restored"));
                }
                self.edit_profile(|profile| {
                    profile.controls.insert(id, value);
                });
                if refresh {
                    self.refresh_controls();
                }
            }
            Err(error) => {
                self.toast(&format!(
                    "{} · {error}",
                    tr("Could not change camera setting")
                ));
                self.refresh_controls();
            }
        }
    }
}
