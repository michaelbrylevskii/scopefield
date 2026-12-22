use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::{Rc, Weak},
    time::Duration,
};

use adw::prelude::*;
use gst::prelude::*;
use gtk::{gio, glib};

use crate::{
    camera::{Camera, Mode, Pixel, Rate, rate_value},
    capture::Capture,
    output,
    recording::Recording,
};

struct Session {
    _watch: gst::bus::BusWatchGuard,
    capture: Capture,
}

enum Select {
    Camera,
    Size,
    Rate,
    Format,
}

#[derive(Default)]
struct Selection {
    cameras: Vec<Camera>,
    preferred_camera: Option<String>,
    modes: Vec<Mode>,
    sizes: Vec<(u32, u32)>,
    rates: Vec<Rate>,
    pixels: Vec<Pixel>,
    active: Option<Mode>,
}

struct Window {
    owner: glib::WeakRef<adw::ApplicationWindow>,
    camera: adw::ComboRow,
    size: adw::ComboRow,
    rate: adw::ComboRow,
    format: adw::ComboRow,
    picture: gtk::Picture,
    status: adw::StatusPage,
    retry: gtk::Button,
    take_photo: gtk::Button,
    record: gtk::Button,
    timer: gtk::Label,
    recording: RefCell<Option<Recording>>,
    finishing: Cell<bool>,
    close_pending: Cell<bool>,
    overlay: adw::ToastOverlay,
    selection: RefCell<Selection>,
    session: RefCell<Option<Session>>,
    updating: Cell<bool>,
    awaiting_frame: Cell<bool>,
    saving: Cell<bool>,
    test_source: bool,
}

pub fn show(app: &adw::Application, test_source: bool) {
    let owner = adw::ApplicationWindow::builder()
        .application(app)
        .title("Scopefield")
        .default_width(1040)
        .default_height(680)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);
    let split = adw::OverlaySplitView::builder()
        .sidebar_position(gtk::PackType::End)
        .min_sidebar_width(258.)
        .max_sidebar_width(340.)
        .sidebar_width_fraction(0.32)
        .show_sidebar(true)
        .build();
    toolbar.set_content(Some(&split));

    let sidebar_toggle = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-right-symbolic")
        .tooltip_text("Camera settings")
        .build();
    split
        .bind_property("show-sidebar", &sidebar_toggle, "active")
        .bidirectional()
        .sync_create()
        .build();
    header.pack_start(&sidebar_toggle);

    let breakpoint = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 760sp").expect("valid breakpoint"),
    );
    breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
    owner.add_breakpoint(breakpoint);

    let camera = adw::ComboRow::builder().title("Camera").build();
    let size = adw::ComboRow::builder().title("Resolution").build();
    let rate = adw::ComboRow::builder().title("Frame rate").build();
    let format = adw::ComboRow::builder().title("Pixel format").build();
    let group = adw::PreferencesGroup::builder()
        .title("Camera settings")
        .build();
    for row in [&camera, &size, &rate, &format] {
        group.add(row);
    }
    let page = adw::PreferencesPage::new();
    page.add(&group);
    split.set_sidebar(Some(&page));

    let preview = gtk::Overlay::new();
    preview.set_vexpand(true);
    let picture = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Contain)
        .hexpand(true)
        .vexpand(true)
        .build();
    preview.set_child(Some(&picture));
    let status = adw::StatusPage::builder()
        .icon_name("camera-web-symbolic")
        .build();
    let retry = gtk::Button::builder()
        .label("Retry camera")
        .halign(gtk::Align::Center)
        .visible(false)
        .build();
    status.set_child(Some(&retry));
    preview.add_overlay(&status);

    let take_photo = gtk::Button::builder()
        .icon_name("camera-photo-symbolic")
        .tooltip_text("Take photo (Ctrl+S)")
        .sensitive(false)
        .css_classes(["suggested-action", "circular"])
        .width_request(52)
        .height_request(52)
        .build();
    take_photo.update_property(&[gtk::accessible::Property::Label("Take photo")]);
    let record = gtk::Button::builder()
        .icon_name("media-record-symbolic")
        .tooltip_text("Start recording (Ctrl+R)")
        .sensitive(false)
        .css_classes(["circular"])
        .width_request(52)
        .height_request(52)
        .build();
    record.update_property(&[gtk::accessible::Property::Label("Record video")]);
    let timer = gtk::Label::builder()
        .width_chars(9)
        .css_classes(["monospace"])
        .visible(false)
        .build();

    let actions = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .margin_top(12)
        .margin_bottom(12)
        .build();
    actions.append(&take_photo);
    actions.append(&record);
    actions.append(&timer);

    let view = gtk::Box::new(gtk::Orientation::Vertical, 0);
    view.append(&preview);
    view.append(&actions);
    let overlay = adw::ToastOverlay::new();
    overlay.set_child(Some(&view));
    split.set_content(Some(&overlay));
    owner.set_content(Some(&toolbar));

    let window = Rc::new(Window {
        owner: owner.downgrade(),
        camera,
        size,
        rate,
        format,
        picture,
        status,
        retry,
        take_photo,
        record,
        timer,
        recording: RefCell::default(),
        finishing: Cell::new(false),
        close_pending: Cell::new(false),
        overlay,
        selection: RefCell::default(),
        session: RefCell::default(),
        updating: Cell::new(false),
        awaiting_frame: Cell::new(false),
        saving: Cell::new(false),
        test_source,
    });
    window.connect(app);
    window.refresh_cameras();
    owner.present();
}

impl Window {
    fn connect(self: &Rc<Self>, app: &adw::Application) {
        let owner = self.owner.upgrade().expect("window is being constructed");
        let state = Rc::clone(self);
        owner.connect_close_request(move |_| {
            if state.recording.borrow().is_some() || state.finishing.get() {
                state.close_pending.set(true);
                state.finish_recording();
                glib::Propagation::Stop
            } else {
                state.stop();
                glib::Propagation::Proceed
            }
        });

        for (row, choice) in [
            (&self.camera, Select::Camera),
            (&self.size, Select::Size),
            (&self.rate, Select::Rate),
            (&self.format, Select::Format),
        ] {
            let weak = Rc::downgrade(self);
            row.connect_selected_notify(move |_| {
                if let Some(window) = weak.upgrade().filter(|window| !window.updating.get()) {
                    match choice {
                        Select::Camera => window.camera_changed(true),
                        Select::Size | Select::Rate | Select::Format => {
                            window.mode_changed(&choice)
                        }
                    }
                }
            });
        }

        let weak = Rc::downgrade(self);
        self.retry.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.camera_changed(false);
            }
        });

        let action = gio::SimpleAction::new("photo", None);
        let weak = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(window) = weak.upgrade() {
                window.photo();
            }
        });
        owner.add_action(&action);
        self.take_photo.set_action_name(Some("win.photo"));

        let action = gio::SimpleAction::new("record", None);
        let weak = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(window) = weak.upgrade().filter(|window| window.record.is_sensitive()) {
                if window.recording.borrow().is_some() {
                    window.finish_recording();
                } else {
                    window.start_recording();
                }
            }
        });
        owner.add_action(&action);
        self.record.set_action_name(Some("win.record"));
        app.set_accels_for_action("win.record", &["<Control>r"]);
        app.set_accels_for_action("win.photo", &["<Control>s"]);

        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_secs(2), move || {
            let Some(window) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            window.refresh_cameras();
            glib::ControlFlow::Continue
        });
    }

    fn refresh_cameras(self: &Rc<Self>) {
        let cameras = if self.test_source {
            vec![Camera::test()]
        } else {
            Camera::discover()
        };
        let mut selection = self.selection.borrow_mut();
        if selection.cameras == cameras && self.camera.model().is_some() {
            return;
        }
        let previous = selected(&self.camera, &selection.cameras);
        let index = selection
            .preferred_camera
            .as_ref()
            .map(|id| cameras.iter().position(|camera| &camera.id == id))
            .unwrap_or_else(|| (!cameras.is_empty()).then_some(0));
        let current = index.and_then(|index| cameras.get(index));
        let changed = previous.as_ref() != current || self.camera.model().is_none();
        self.updating.set(true);
        fill(
            &self.camera,
            cameras.iter().map(|camera| camera.label.clone()),
            index,
        );
        self.updating.set(false);
        selection.cameras = cameras;
        drop(selection);
        if changed {
            self.finish_recording();
            self.camera_changed(false);
        } else {
            self.update_recording_controls();
        }
    }

    fn camera_changed(self: &Rc<Self>, remember: bool) {
        self.stop();
        let mut selection = self.selection.borrow_mut();
        let camera = selected(&self.camera, &selection.cameras);
        if selection.preferred_camera.is_none() || remember {
            selection.preferred_camera = camera.as_ref().map(|camera| camera.id.clone());
        }
        selection.active = None;
        let result = camera.as_ref().map(Camera::modes).transpose();
        selection.modes = match &result {
            Ok(Some(modes)) => modes.clone(),
            _ => Vec::new(),
        };
        drop(selection);

        self.update_modes(None, None, None);
        match (camera, result) {
            (Some(camera), Ok(_)) => {
                if let Some(mode) = self.selection.borrow().active {
                    self.start(&camera, mode);
                } else {
                    self.show_status("No supported capture modes", "Try another camera.");
                }
            }
            (Some(_), Err(error)) => {
                self.show_status("Could not open camera", &format!("{error:#}"))
            }
            (None, _) => self.show_status(
                "No camera selected",
                "Connect a USB camera or choose an available camera.",
            ),
        }
    }

    fn mode_changed(self: &Rc<Self>, choice: &Select) {
        let selection = self.selection.borrow();
        let Some(camera) = selected(&self.camera, &selection.cameras) else {
            return;
        };
        let old = selection.active;
        let size = selected(&self.size, &selection.sizes);
        let rate = selected(&self.rate, &selection.rates);
        let pixel = selected(&self.format, &selection.pixels);
        drop(selection);

        let rate = if matches!(choice, Select::Size) {
            old.map(|mode| mode.rate)
        } else {
            rate
        };
        let pixel = if matches!(choice, Select::Format) {
            pixel
        } else {
            old.map(|mode| mode.pixel)
        };
        self.update_modes(size, rate, pixel);
        let current = self.selection.borrow().active;
        if current != old
            && let Some(mode) = current
        {
            self.stop();
            self.start(&camera, mode);
        }
    }

    fn update_modes(&self, size: Option<(u32, u32)>, rate: Option<Rate>, pixel: Option<Pixel>) {
        let mut selection = self.selection.borrow_mut();
        let modes = &selection.modes;
        let sizes = distinct(modes.iter().map(|mode| mode.size));
        let size = size
            .filter(|size| sizes.contains(size))
            .or_else(|| {
                sizes
                    .iter()
                    .rev()
                    .find(|&&(w, h)| w <= 1280 && h <= 720)
                    .copied()
            })
            .or_else(|| sizes.first().copied());
        let mut rates = distinct(
            modes
                .iter()
                .filter(|m| Some(m.size) == size)
                .map(|m| m.rate),
        );
        rates.sort_by(|&a, &b| rate_value(a).total_cmp(&rate_value(b)));
        let rate = rate
            .filter(|rate| rates.contains(rate))
            .or_else(|| {
                rates
                    .iter()
                    .rev()
                    .find(|&&rate| rate_value(rate) <= 30.)
                    .copied()
            })
            .or_else(|| rates.first().copied());
        let pixels = distinct(
            modes
                .iter()
                .filter(|m| Some(m.size) == size && Some(m.rate) == rate)
                .map(|m| m.pixel),
        );
        let pixel = pixel
            .filter(|pixel| pixels.contains(pixel))
            .or_else(|| pixels.first().copied());
        selection.active = modes
            .iter()
            .copied()
            .find(|m| Some(m.size) == size && Some(m.rate) == rate && Some(m.pixel) == pixel);

        self.updating.set(true);
        fill(
            &self.size,
            sizes.iter().map(|(w, h)| format!("{w} × {h}")),
            position(&sizes, size),
        );
        fill(
            &self.rate,
            rates.iter().map(|&rate| match rate {
                Some((num, 1)) => format!("{num} FPS"),
                Some(_) => format!("{:.3} FPS", rate_value(rate)),
                None => "Automatic".into(),
            }),
            position(&rates, rate),
        );
        fill(
            &self.format,
            pixels.iter().map(|pixel| pixel.label().to_string()),
            position(&pixels, pixel),
        );
        self.updating.set(false);
        selection.sizes = sizes;
        selection.rates = rates;
        selection.pixels = pixels;
    }

    fn start(self: &Rc<Self>, camera: &Camera, mode: Mode) {
        let result = (|| -> anyhow::Result<Session> {
            let capture = Capture::new(camera, mode, true)?;
            self.picture.set_paintable(capture.paintable().as_ref());
            let bus = capture.pipeline.bus().expect("pipeline has a bus");
            let weak: Weak<Self> = Rc::downgrade(self);
            let watch = bus.add_watch_local(move |_, message| {
                let Some(window) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                match message.view() {
                    gst::MessageView::Error(error) => {
                        window.finish_recording();
                        window.show_status("Camera unavailable", &error.error().to_string());
                    }
                    gst::MessageView::Eos(_) => {
                        window.finish_recording();
                        window.show_status(
                            "Camera stopped",
                            "Reconnect the camera or select another mode.",
                        );
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })?;
            capture.pipeline.set_state(gst::State::Playing)?;
            Ok(Session {
                _watch: watch,
                capture,
            })
        })();
        match result {
            Ok(session) => {
                self.show_status("Starting camera…", "");
                self.awaiting_frame.set(true);
                *self.session.borrow_mut() = Some(session);
                self.wait_for_frame();
            }
            Err(error) => self.show_status("Could not start camera", &format!("{error:#}")),
        }
    }

    fn wait_for_frame(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let frames = self
            .session
            .borrow()
            .as_ref()
            .unwrap()
            .capture
            .frames
            .clone();
        let started = std::time::Instant::now();
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(window) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !window
                .session
                .borrow()
                .as_ref()
                .is_some_and(|session| session.capture.frames == frames)
                || !window.awaiting_frame.get()
            {
                return glib::ControlFlow::Break;
            }
            if frames
                .property::<Option<gst::Sample>>("last-sample")
                .is_some()
            {
                window.awaiting_frame.set(false);
                window.status.set_visible(false);
                window.take_photo.set_sensitive(!window.saving.get());
                window.update_recording_controls();
                return glib::ControlFlow::Break;
            }
            if started.elapsed() > Duration::from_secs(8) {
                window.show_status(
                    "No frames received",
                    "Try reconnecting the camera or choosing another mode.",
                );
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn stop(&self) {
        self.session.borrow_mut().take();
        self.picture.set_paintable(None::<&gtk::gdk::Paintable>);
        self.take_photo.set_sensitive(false);
        self.record.set_sensitive(false);
    }

    fn show_status(&self, title: &str, description: &str) {
        self.awaiting_frame.set(false);
        self.retry.set_visible(
            self.camera.selected() != gtk::INVALID_LIST_POSITION && title != "Starting camera…",
        );
        self.status.set_title(title);
        self.status.set_description(Some(description));
        self.status.set_visible(true);
        self.take_photo.set_sensitive(false);
        self.update_recording_controls();
    }

    fn start_recording(self: &Rc<Self>) {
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
            Recording::start(
                &capture.feed,
                &sample,
                &output::videos_directory(),
                output::default_stem()?,
            )
        })();
        match result {
            Ok(recording) => {
                let started = recording.started;
                *self.recording.borrow_mut() = Some(recording);
                self.timer.set_label("00:00");
                self.watch_recording(started);
            }
            Err(error) => self.overlay.add_toast(adw::Toast::new(&format!(
                "Could not record video: {error:#}"
            ))),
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
                window
                    .overlay
                    .add_toast(adw::Toast::new(&format!("Recording stopped: {error:#}")));
                return glib::ControlFlow::Break;
            }
            let seconds = active.started.elapsed().as_secs();
            window
                .timer
                .set_label(&format!("{:02}:{:02}", seconds / 60, seconds % 60));
            glib::ControlFlow::Continue
        });
    }

    fn finish_recording(self: &Rc<Self>) {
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
                        format!("Saved {name}")
                    } else {
                        format!("Saved {name} · dropped frames: {}", video.dropped)
                    }
                }
                Ok(Err(error)) => format!("Video could not be saved: {error:#}"),
                Err(_) => "Video could not be saved".into(),
            };
            window.overlay.add_toast(adw::Toast::new(&message));
        });
    }

    fn update_recording_controls(&self) {
        let recording = self.recording.borrow().is_some();
        let finishing = self.finishing.get();
        if recording {
            self.record.add_css_class("destructive-action");
        } else {
            self.record.remove_css_class("destructive-action");
        }
        self.record
            .set_sensitive(recording || (!finishing && !self.status.is_visible()));
        self.record.set_icon_name(if recording {
            "media-playback-stop-symbolic"
        } else {
            "media-record-symbolic"
        });
        self.record.set_tooltip_text(Some(if recording {
            "Stop recording (Ctrl+R)"
        } else {
            "Start recording (Ctrl+R)"
        }));
        self.timer.set_visible(recording || finishing);
        if finishing {
            self.timer.set_label("Saving…");
        }
        for row in [&self.camera, &self.size, &self.rate, &self.format] {
            let has_items = row.model().is_some_and(|model| model.n_items() > 0);
            row.set_sensitive(!recording && !finishing && has_items);
        }
    }

    fn photo(self: &Rc<Self>) {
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
            self.overlay
                .add_toast(adw::Toast::new("Waiting for a camera frame"));
            return;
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
            let result = gio::spawn_blocking(move || {
                output::save_photo(&sample, &output::photos_directory())
            })
            .await;
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.saving.set(false);
            window.take_photo.set_sensitive(!window.status.is_visible());
            let message = match result {
                Ok(Ok(path)) => format!(
                    "Saved {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                Ok(Err(error)) => format!("Photo could not be saved: {error:#}"),
                Err(_) => "Photo could not be saved".into(),
            };
            window.overlay.add_toast(adw::Toast::new(&message));
        });
    }
}

fn distinct<T: Ord>(values: impl Iterator<Item = T>) -> Vec<T> {
    values.collect::<BTreeSet<_>>().into_iter().collect()
}

fn position<T: PartialEq>(values: &[T], value: Option<T>) -> Option<usize> {
    value.and_then(|value| values.iter().position(|item| *item == value))
}

fn selected<T: Clone>(row: &adw::ComboRow, values: &[T]) -> Option<T> {
    values.get(row.selected() as usize).cloned()
}

fn fill(row: &adw::ComboRow, labels: impl Iterator<Item = String>, index: Option<usize>) {
    let list = gtk::StringList::new(&[]);
    for label in labels {
        list.append(&label);
    }
    row.set_model(Some(&list));
    row.set_selected(index.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32));
    row.set_sensitive(list.n_items() > 0);
}
