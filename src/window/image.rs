use super::*;
use crate::controls::{self, Kind};
use v4l::Device;

impl Window {
    pub(super) fn open_image_controls(self: &Rc<Self>) {
        let Some(device) = self.control_device() else {
            return;
        };
        let saved = self.settings.borrow().profile().controls.clone();
        if !controls::restore(&device, &saved) {
            self.toast(tr("Some camera adjustments could not be restored"));
        }
        let missing = controls::list(&device)
            .into_iter()
            .filter(|control| !saved.contains_key(&control.id))
            .filter_map(|control| Some((control.id, control.read(&device)?)))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            self.mutate_settings(|settings| settings.profile_mut().controls.extend(missing));
        }
        self.render_controls(&device);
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
        let Some(device) = self.control_device() else {
            return;
        };
        let Some(control) = controls::find(&device, id) else {
            return;
        };
        match control.write(&device, value) {
            Ok(()) => {
                let value = control.read(&device).unwrap_or(value);
                self.mutate_settings(|settings| {
                    settings.profile_mut().controls.insert(id, value);
                });
                if refresh {
                    let settings = self.settings.borrow();
                    if !controls::restore(&device, &settings.profile().controls) {
                        self.toast(tr("Some camera adjustments could not be restored"));
                    }
                    self.render_controls(&device);
                }
            }
            Err(error) => {
                self.toast(&format!(
                    "{} · {error}",
                    tr("Could not change camera setting")
                ));
                self.render_controls(&device);
            }
        }
    }

    fn control_device(&self) -> Option<Device> {
        let selection = self.selection.borrow();
        let camera = selected(&self.camera, &selection.cameras)?;
        Device::with_path(camera.device?).ok()
    }
}
