mod image;
mod photo;
mod preferences;
mod profiles;
mod recording_panel;
mod shutter;
mod video;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use adw::prelude::*;
use gst::prelude::*;
use gtk::{gio, glib};

use crate::{
    camera::{Camera, Mode, Pixel, Rate, rate_value},
    capture::Capture,
    i18n::{self, tr},
    output::{FileTarget, Media},
    recording::Recording,
    settings::Settings,
};

struct Session {
    _watch: gst::bus::BusWatchGuard,
    capture: Capture,
    adjustments: Option<crate::controls::Adjustments>,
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
    image_controls: adw::PreferencesGroup,
    reset_image: gtk::Button,
    control_rows: RefCell<Vec<gtk::Widget>>,
    picture: gtk::Picture,
    status: adw::StatusPage,
    retry: gtk::Button,
    alternative: gtk::DropDown,
    take_photo: gtk::Button,
    photo_countdown: gtk::Label,
    photo_deadline: Cell<Option<Instant>>,
    record: gtk::Button,
    timer: gtk::Label,
    recording: RefCell<Option<Recording>>,
    recording_panel: recording_panel::RecordingPanel,
    finishing: Cell<bool>,
    close_pending: Cell<bool>,
    settings: RefCell<Settings>,
    settings_path: std::path::PathBuf,
    settings_writable: bool,
    profiles: gtk::DropDown,
    profile_panel: profiles::Profiles,
    shutter_panel: shutter::ShutterPanel,
    shutter: RefCell<shutter::ShutterState>,
    preferences: preferences::Preferences,
    split: adw::OverlaySplitView,
    preview_toasts: adw::ToastOverlay,
    window_toasts: adw::ToastOverlay,
    selection: RefCell<Selection>,
    session: RefCell<Option<Session>>,
    updating: Cell<bool>,
    awaiting_frame: Cell<bool>,
    saving: Cell<bool>,
    test_source: bool,
}

pub fn install_style() {
    let display = gtk::gdk::Display::default().expect("GTK has a display");
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("window/capture.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

pub fn show(app: &adw::Application, test_source: bool) {
    let settings_path = if test_source {
        Settings::path().with_file_name("test-settings.json")
    } else {
        Settings::path()
    };
    build_window(app, test_source, settings_path);
}

fn build_window(
    app: &adw::Application,
    test_source: bool,
    settings_path: std::path::PathBuf,
) -> Rc<Window> {
    let loaded = Settings::load(&settings_path);
    let settings_writable = loaded.is_ok();
    let settings_error = loaded.as_ref().err().map(|error| format!("{error:#}"));
    let mut settings = loaded.unwrap_or_default();
    i18n::set_language(settings.language);
    if settings.profiles.len() == 1
        && settings.profile().name == "Default"
        && !settings_path.exists()
    {
        settings.profiles[0].name = tr("Default").into();
    }
    if test_source && !settings_path.exists() {
        settings.profiles[0].camera = Some(Camera::test().id);
    }
    settings.theme.apply();
    let preferences = preferences::Preferences::new(&settings);

    let owner = adw::ApplicationWindow::builder()
        .application(app)
        .title("Scopefield")
        .icon_name(crate::APP_ID)
        .default_width(1040)
        .default_height(680)
        .width_request(360)
        .height_request(340)
        .build();
    owner.add_css_class("capture-view");

    let toolbar = adw::ToolbarView::builder()
        .extend_content_to_top_edge(true)
        .build();
    let header = adw::HeaderBar::builder()
        .show_title(false)
        .css_classes(["capture-header"])
        .build();
    toolbar.add_top_bar(&header);
    let header_controls = gtk::Box::builder()
        .spacing(6)
        .valign(gtk::Align::Center)
        .build();
    header.pack_end(&header_controls);

    let split = adw::OverlaySplitView::builder()
        .sidebar_position(gtk::PackType::End)
        .min_sidebar_width(258.)
        .max_sidebar_width(340.)
        .sidebar_width_fraction(0.32)
        .show_sidebar(true)
        .build();

    let sidebar_toggle = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-right-symbolic")
        .css_classes(["capture-sidebar-toggle"])
        .tooltip_text(tr("Camera settings"))
        .build();
    split
        .bind_property("show-sidebar", &sidebar_toggle, "active")
        .bidirectional()
        .sync_create()
        .build();

    let preferences_button = gtk::Button::builder()
        .icon_name("emblem-system-symbolic")
        .css_classes(["capture-header-control"])
        .tooltip_text(tr("Settings"))
        .build();
    preferences_button.update_property(&[gtk::accessible::Property::Label(tr("Settings"))]);
    let preferences_dialog = preferences.dialog.downgrade();
    preferences_button.connect_clicked(move |button| {
        if let Some(dialog) = preferences_dialog.upgrade() {
            dialog.present(Some(button));
        }
    });

    let profiles = gtk::DropDown::builder()
        .factory(&dropdown_label(13))
        .list_factory(&dropdown_label(35))
        .css_classes(["capture-header-control"])
        .tooltip_text(tr("Current profile"))
        .build();
    profiles.update_property(&[gtk::accessible::Property::Label(tr("Current profile"))]);
    let profile_panel = profiles::Profiles::new();
    header_controls.append(&profile_panel.manage);
    header_controls.append(&profile_panel.quick_save);
    header_controls.append(&profiles);
    header_controls.append(&preferences_button);
    header_controls.append(&sidebar_toggle);

    let sidebar_toolbar = adw::ToolbarView::new();
    let sidebar_header = adw::HeaderBar::builder().show_title(false).build();
    sidebar_toolbar.add_top_bar(&sidebar_header);
    let close_sidebar = gtk::Button::builder()
        .icon_name("sidebar-show-right-symbolic")
        .tooltip_text(tr("Hide camera settings"))
        .build();
    close_sidebar.update_property(&[gtk::accessible::Property::Label(tr("Hide camera settings"))]);
    split
        .bind_property("collapsed", &close_sidebar, "visible")
        .sync_create()
        .build();
    let split_ref = split.downgrade();
    close_sidebar.connect_clicked(move |_| {
        if let Some(split) = split_ref.upgrade() {
            split.set_show_sidebar(false);
        }
    });
    sidebar_header.pack_start(&close_sidebar);

    let breakpoint = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 760sp").expect("valid breakpoint"),
    );
    breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
    breakpoint.add_setter(&split, "show-sidebar", Some(&false.to_value()));
    owner.add_breakpoint(breakpoint);

    let camera = adw::ComboRow::builder().title(tr("Camera")).build();
    let size = adw::ComboRow::builder().title(tr("Resolution")).build();
    let rate = adw::ComboRow::builder().title(tr("Frame rate")).build();
    let format = adw::ComboRow::builder().title(tr("Pixel format")).build();
    let group = adw::PreferencesGroup::builder()
        .title(tr("Camera settings"))
        .build();
    for row in [&camera, &size, &rate, &format] {
        group.add(row);
    }
    let page = adw::PreferencesPage::new();
    page.add(&group);
    let image_controls = adw::PreferencesGroup::builder()
        .title(tr("Image"))
        .visible(false)
        .build();
    let reset_image = gtk::Button::builder()
        .label(tr("Reset"))
        .tooltip_text(tr("Reset image settings to camera defaults"))
        .css_classes(["flat"])
        .valign(gtk::Align::Center)
        .build();
    image_controls.set_header_suffix(Some(&reset_image));
    page.add(&image_controls);
    let recording_panel = recording_panel::RecordingPanel::new(test_source);
    page.add(&recording_panel.group);
    let shutter_panel = shutter::ShutterPanel::new();
    page.add(&shutter_panel.group);
    sidebar_toolbar.set_content(Some(&page));
    split.set_sidebar(Some(&sidebar_toolbar));

    let preview = gtk::Overlay::new();
    preview.set_vexpand(true);
    preview.add_css_class("capture-preview");
    let picture = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Contain)
        .hexpand(true)
        .vexpand(true)
        .build();
    preview.set_child(Some(&picture));
    let status = adw::StatusPage::builder()
        .icon_name("camera-web-symbolic")
        .css_classes(["capture-status"])
        .build();
    toolbar
        .bind_property("top-bar-height", &status, "margin-top")
        .sync_create()
        .build();
    let retry = gtk::Button::builder()
        .label(tr("Retry camera"))
        .css_classes(["capture-retry"])
        .halign(gtk::Align::Center)
        .visible(false)
        .build();
    let status_actions = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    let alternative = gtk::DropDown::builder()
        .factory(&dropdown_label(25))
        .list_factory(&dropdown_label(34))
        .css_classes(["capture-alternative"])
        .visible(false)
        .build();
    alternative.update_property(&[gtk::accessible::Property::Label(tr("Choose a camera"))]);
    status_actions.append(&alternative);
    status_actions.append(&retry);
    status.set_child(Some(&status_actions));
    preview.add_overlay(&status);
    let photo_countdown = gtk::Label::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .width_request(52)
        .height_request(52)
        .css_classes(["capture-countdown", "title-1"])
        .visible(false)
        .build();
    toolbar
        .bind_property("top-bar-height", &photo_countdown, "margin-top")
        .transform_to(|_, height: i32| Some(height + 12))
        .sync_create()
        .build();
    preview.add_overlay(&photo_countdown);

    let photo_icon = gtk::Image::builder()
        .icon_name("camera-photo-symbolic")
        .pixel_size(28)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    let take_photo = gtk::Button::builder()
        .child(&photo_icon)
        .tooltip_text(tr("Take photo (Ctrl+S)"))
        .sensitive(false)
        .css_classes(["capture-photo", "circular"])
        .valign(gtk::Align::Center)
        .width_request(64)
        .height_request(64)
        .build();
    take_photo.update_property(&[gtk::accessible::Property::Label(tr("Take photo"))]);
    let record = gtk::Button::builder()
        .icon_name("media-record-symbolic")
        .tooltip_text(tr("Start recording (Ctrl+R)"))
        .sensitive(false)
        .css_classes(["capture-record", "circular"])
        .valign(gtk::Align::Center)
        .width_request(54)
        .height_request(54)
        .build();
    record.update_property(&[gtk::accessible::Property::Label(tr("Record video"))]);
    let timer = gtk::Label::builder()
        .valign(gtk::Align::Center)
        .css_classes(["capture-timer", "monospace"])
        .visible(false)
        .build();

    let preview_toasts = adw::ToastOverlay::new();
    preview_toasts.add_css_class("capture-toasts");
    preview_toasts.set_valign(gtk::Align::Center);

    let actions = gtk::Box::builder()
        .spacing(10)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .margin_start(18)
        .margin_end(18)
        .margin_bottom(18)
        .build();
    actions.append(&preview_toasts);
    actions.append(&timer);
    actions.append(&take_photo);
    actions.append(&record);
    preview.add_overlay(&actions);

    let window_toasts = adw::ToastOverlay::new();
    toolbar.set_content(Some(&preview));
    split.set_content(Some(&toolbar));
    window_toasts.set_child(Some(&split));
    owner.set_content(Some(&window_toasts));

    let window = Rc::new(Window {
        owner: owner.downgrade(),
        camera,
        size,
        rate,
        format,
        image_controls,
        reset_image,
        control_rows: RefCell::default(),
        picture,
        status,
        retry,
        alternative,
        take_photo,
        photo_countdown,
        photo_deadline: Cell::new(None),
        record,
        timer,
        recording: RefCell::default(),
        recording_panel,
        finishing: Cell::new(false),
        close_pending: Cell::new(false),
        settings: RefCell::new(settings),
        settings_path,
        settings_writable,
        profiles,
        profile_panel,
        shutter_panel,
        shutter: RefCell::default(),
        preferences,
        split,
        preview_toasts,
        window_toasts,
        selection: RefCell::default(),
        session: RefCell::default(),
        updating: Cell::new(false),
        awaiting_frame: Cell::new(false),
        saving: Cell::new(false),
        test_source,
    });
    window.sync_profile_picker();
    window.preferences.sync(&window.settings.borrow());
    window.connect(app);
    window.refresh_audio_inputs();
    window.refresh_cameras();
    if let Some(error) = settings_error {
        window.toast(&format!("{} · {error}", tr("Settings could not be read")));
    }
    owner.present();
    window
}

impl Window {
    fn connect(self: &Rc<Self>, app: &adw::Application) {
        self.preferences.connect(self);
        self.profile_panel.connect(self, app);
        let weak = Rc::downgrade(self);
        self.reset_image.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.confirm_reset_image();
            }
        });
        let weak = Rc::downgrade(self);
        self.alternative.connect_selected_notify(move |picker| {
            if let Some(window) = weak.upgrade().filter(|window| !window.updating.get())
                && !window.camera_locked()
                && picker.selected() > 0
                && picker.selected() != gtk::INVALID_LIST_POSITION
            {
                window.camera.set_selected(picker.selected());
            }
        });
        self.shutter_panel.connect(self);
        self.recording_panel.connect(self);
        let weak = Rc::downgrade(self);
        self.profiles.connect_selected_notify(move |picker| {
            if let Some(window) = weak.upgrade().filter(|window| !window.updating.get()) {
                window.profile_switch(picker.selected() as usize);
            }
        });
        let owner = self.owner.upgrade().expect("window is being constructed");
        let state = Rc::clone(self);
        owner.connect_close_request(move |_| {
            if state.recording.borrow().is_some() || state.finishing.get() {
                state.close_pending.set(true);
                state.finish_recording();
                glib::Propagation::Stop
            } else {
                if state.settings.borrow().modified() {
                    state.resolve_edits(None);
                    return glib::Propagation::Stop;
                }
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
            window.refresh_shutter();
            window.refresh_audio_inputs();
            glib::ControlFlow::Continue
        });
    }

    fn refresh_cameras(self: &Rc<Self>) {
        let cameras = if self.test_source {
            vec![Camera::test()]
        } else {
            Camera::discover()
        };
        self.set_cameras(cameras, false);
    }

    fn selected_camera(&self, selection: &Selection) -> Option<Camera> {
        let index = self.camera.selected().checked_sub(1)?;
        selection.cameras.get(index as usize).cloned()
    }

    fn set_cameras(self: &Rc<Self>, cameras: Vec<Camera>, force: bool) {
        let wanted = self.settings.borrow().profile().camera.clone();
        let mut selection = self.selection.borrow_mut();
        if !force && selection.cameras == cameras && self.camera.model().is_some() {
            return;
        }
        let previous = self.selected_camera(&selection);
        let index = crate::camera::matching_index(&cameras, wanted.as_deref());
        let current = index.and_then(|index| cameras.get(index));
        let changed = force || previous.as_ref() != current || self.camera.model().is_none();
        let missing = current.is_none();
        self.updating.set(true);
        fill(
            &self.camera,
            std::iter::once(tr("Camera off").to_owned())
                .chain(cameras.iter().map(|camera| camera.label.clone())),
            Some(index.map_or(0, |index| index + 1)),
        );
        let choices = gtk::StringList::new(&[tr("Choose a camera…")]);
        for device in &cameras {
            choices.append(&device.label);
        }
        self.alternative.set_model(Some(&choices));
        self.alternative.set_selected(0);
        self.updating.set(false);
        selection.cameras = cameras;
        drop(selection);
        if changed {
            self.finish_recording();
        }
        if changed || missing {
            self.camera_changed(false);
        } else {
            self.update_recording_controls();
        }
    }

    fn camera_changed(self: &Rc<Self>, remember: bool) {
        self.stop();
        let mut selection = self.selection.borrow_mut();
        let camera = self.selected_camera(&selection);
        selection.active = None;
        let result = camera.as_ref().map(Camera::modes).transpose();
        selection.modes = match &result {
            Ok(Some(modes)) => modes.clone(),
            _ => Vec::new(),
        };
        drop(selection);

        let saved = {
            let settings = self.settings.borrow();
            let profile = settings.profile();
            camera
                .as_ref()
                .filter(|camera| Some(&camera.id) == profile.camera.as_ref())
                .and(profile.mode)
        };
        self.update_modes(
            saved.map(|mode| mode.size),
            saved.map(|mode| mode.rate),
            saved.map(|mode| mode.pixel),
        );
        if let Some(camera) = &camera
            && remember
        {
            self.remember_capture(camera, self.selection.borrow().active);
        }
        self.arm_shutter(camera.as_ref());
        match (camera, result) {
            (Some(camera), Ok(_)) => {
                if let Some(mode) = self.selection.borrow().active {
                    self.start(&camera, mode);
                } else {
                    self.show_status("No supported capture modes", tr("Try another camera."));
                }
            }
            (Some(_), Err(error)) => {
                self.show_status("Could not open camera", &format!("{error:#}"))
            }
            (None, _) => {
                if remember {
                    self.edit_profile(|profile| {
                        profile.camera = None;
                        profile.camera_label = None;
                        profile.mode = None;
                        profile.controls.clear();
                        profile.shutter.button = None;
                    });
                }
                let settings = self.settings.borrow();
                let profile = settings.profile();
                let title = if profile.camera.is_some() {
                    "Profile camera disconnected"
                } else {
                    "No camera selected"
                };
                let hint = if self.selection.borrow().cameras.is_empty() {
                    tr("Connect a USB camera to continue.")
                } else if profile.camera.is_some() {
                    tr("Reconnect it or choose another camera below.")
                } else {
                    tr("Choose a camera to start the preview.")
                };
                let description = profile
                    .camera_title()
                    .map_or_else(|| hint.into(), |name| format!("{name}\n{hint}"));
                self.show_status(title, &description);
            }
        }
    }

    fn mode_changed(self: &Rc<Self>, choice: &Select) {
        let selection = self.selection.borrow();
        let Some(camera) = self.selected_camera(&selection) else {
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
            self.remember_capture(&camera, Some(mode));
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
                None => tr("Automatic").into(),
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
                        window.stream_failed("Camera unavailable", error.error().to_string());
                    }
                    gst::MessageView::Eos(_) => {
                        window.stream_failed(
                            "Camera stopped",
                            tr("Reconnect the camera or select another mode.").into(),
                        );
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })?;
            if let Err(error) = capture.pipeline.set_state(gst::State::Playing) {
                if let Some(message) = bus.pop_filtered(&[gst::MessageType::Error])
                    && let gst::MessageView::Error(detail) = message.view()
                {
                    return Err(anyhow::anyhow!("{}", detail.error()));
                }
                return Err(error.into());
            }
            Ok(Session {
                _watch: watch,
                capture,
                adjustments: None,
            })
        })();
        match result {
            Ok(session) => {
                if self.picture.paintable().is_none() {
                    self.show_preview_frames(session.capture.frames.clone());
                }
                self.show_status("Starting camera…", "");
                self.awaiting_frame.set(true);
                *self.session.borrow_mut() = Some(session);
                self.wait_for_frame();
            }
            Err(error) => {
                self.stop();
                self.show_status("Could not start camera", &format!("{error:#}"));
            }
        }
    }

    fn show_preview_frames(self: &Rc<Self>, frames: gst_app::AppSink) {
        let weak = Rc::downgrade(self);
        let previous = RefCell::<Option<gst::Sample>>::new(None);
        self.picture.add_tick_callback(move |picture, _| {
            let Some(window) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !window
                .session
                .borrow()
                .as_ref()
                .is_some_and(|session| session.capture.frames == frames)
            {
                return glib::ControlFlow::Break;
            }
            if let Some(sample) = frames.property::<Option<gst::Sample>>("last-sample")
                && sample.buffer().map(gst::BufferRef::as_ptr)
                    != previous
                        .borrow()
                        .as_deref()
                        .and_then(gst::SampleRef::buffer)
                        .map(gst::BufferRef::as_ptr)
                && let Ok(texture) = crate::capture::preview_texture(&sample)
            {
                picture.set_paintable(Some(&texture));
                previous.replace(Some(sample));
            }
            glib::ControlFlow::Continue
        });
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
                window.open_image_controls();
                return glib::ControlFlow::Break;
            }
            if started.elapsed() > Duration::from_secs(8) {
                window.stop();
                window.show_status(
                    "No frames received",
                    tr("Try reconnecting the camera or choosing another mode."),
                );
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn stream_failed(self: &Rc<Self>, title: &'static str, detail: String) {
        self.finish_recording();
        self.show_status(title, &detail);
        let frames = self
            .session
            .borrow()
            .as_ref()
            .map(|session| session.capture.frames.clone());
        let weak = Rc::downgrade(self);
        // Release the pipeline after its current bus callback has returned.
        glib::idle_add_local_once(move || {
            if let Some(window) = weak.upgrade() {
                let current = window
                    .session
                    .borrow()
                    .as_ref()
                    .is_some_and(|session| frames.as_ref() == Some(&session.capture.frames));
                if current {
                    window.stop();
                }
            }
        });
    }

    fn stop(&self) {
        self.cancel_delayed_photo();
        self.clear_image_controls();
        self.session.borrow_mut().take();
        self.picture.set_paintable(None::<&gtk::gdk::Paintable>);
        self.take_photo.set_sensitive(false);
        self.record.set_sensitive(false);
    }

    fn show_status(&self, title: &'static str, description: &str) {
        self.cancel_delayed_photo();
        self.awaiting_frame.set(false);
        self.retry
            .set_visible(self.camera.selected() > 0 && title != "Starting camera…");
        self.status.set_title(tr(title));
        self.alternative.set_visible(
            self.camera.selected() == 0
                && self
                    .alternative
                    .model()
                    .is_some_and(|choices| choices.n_items() > 1),
        );
        self.status
            .set_description(Some(&glib::markup_escape_text(description)));
        self.status.set_visible(true);
        self.take_photo.set_sensitive(false);
        self.update_recording_controls();
    }

    fn apply_profile(self: &Rc<Self>) {
        let cameras = self.selection.borrow().cameras.clone();
        self.set_cameras(cameras, true);
    }

    fn remember_capture(&self, camera: &Camera, mode: Option<Mode>) {
        self.edit_profile(|profile| {
            if profile.camera.as_ref() != Some(&camera.id) {
                profile.camera_label = Some(camera.title().to_string());
                profile.controls.clear();
                if profile.camera.is_some() {
                    profile.shutter.button = None;
                }
            }
            profile.camera = Some(camera.id.clone());
            profile.mode = mode;
        });
    }

    fn mutate_settings(&self, mutate: impl FnOnce(&mut Settings)) {
        mutate(&mut self.settings.borrow_mut());
        let settings = self.settings.borrow();
        self.preferences.sync(&settings);
        self.write_settings(&settings);
    }

    fn write_settings(&self, settings: &Settings) -> bool {
        if !self.settings_writable {
            self.toast(tr("Settings could not be saved"));
            return false;
        }
        if let Err(error) = settings.save(&self.settings_path) {
            self.toast(&format!(
                "{} · {error:#}",
                tr("Settings could not be saved")
            ));
            return false;
        }
        true
    }

    fn camera_locked(&self) -> bool {
        self.recording.borrow().is_some() || self.finishing.get()
    }

    fn toast(&self, message: &str) {
        let toast = adw::Toast::new(message);
        toast.set_use_markup(false);
        if self.profile_panel.dialog.is_mapped() {
            self.profile_panel.dialog.add_toast(toast);
            return;
        }
        if self.preferences.dialog.is_mapped() {
            self.preferences.dialog.add_toast(toast);
            return;
        }
        let sidebar_covers_preview = self.split.is_collapsed() && self.split.shows_sidebar();
        if self.preview_toasts.is_mapped() && !sidebar_covers_preview {
            self.preview_toasts.add_toast(toast);
        } else {
            self.window_toasts.add_toast(toast);
        }
    }
}

fn dropdown_label(limit: i32) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let label = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(limit)
            .xalign(0.)
            .build();
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        if let Some(label) = item.child().and_downcast::<gtk::Label>()
            && let Some(value) = item.item().and_downcast::<gtk::StringObject>()
        {
            label.set_text(&value.string());
        }
    });
    factory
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
    let labels = labels.collect::<Vec<_>>();
    let unchanged = row
        .model()
        .and_downcast::<gtk::StringList>()
        .is_some_and(|list| {
            list.n_items() as usize == labels.len()
                && labels
                    .iter()
                    .enumerate()
                    .all(|(index, label)| list.string(index as u32).as_deref() == Some(label))
        });
    if !unchanged {
        let strings = labels.iter().map(String::as_str).collect::<Vec<_>>();
        row.set_model(Some(&gtk::StringList::new(&strings)));
    }
    let selected = index.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32);
    if row.selected() != selected {
        row.set_selected(selected);
    }
    row.set_sensitive(!labels.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::options::{AudioCodec, AudioInput, Container, Options, VideoCodec};
    use crate::settings::PhotoFormat;

    #[test]
    #[ignore = "requires a GTK display"]
    fn live_capture_profiles_and_camera_hotplug() {
        gst::init().unwrap();
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("io.github.michaelbrylevskii.Scopefield.Test")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.connect_startup(|_| {
            crate::install_resources();
            install_style();
        });
        app.register(gio::Cancellable::NONE).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let settings_path = directory.path().join("settings.json");
        let window = build_window(&app, true, settings_path.clone());

        let context = glib::MainContext::default();
        let wait_for_mode = |expected_size, expected_rate| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                context.iteration(false);
                let ready = window
                    .session
                    .borrow()
                    .as_ref()
                    .and_then(|session| session.capture.latest())
                    .and_then(|sample| gst_video::VideoInfo::from_caps(sample.caps()?).ok())
                    .is_some_and(|info| {
                        (info.width(), info.height()) == expected_size
                            && info.fps() == expected_rate
                    });
                if ready && !window.status.is_visible() && window.picture.paintable().is_some() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "camera status: {}",
                    window.status.title()
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        wait_for_mode((1280, 720), gst::Fraction::new(30, 1));
        let owner = window.owner.upgrade().unwrap();
        assert_eq!(owner.icon_name().as_deref(), Some(crate::APP_ID));
        assert!(
            gtk::IconTheme::for_display(&gtk::prelude::WidgetExt::display(&owner))
                .has_icon(crate::APP_ID)
        );
        assert!(!window.profile_panel.quick_save.is_sensitive());
        let settings_button = window
            .profiles
            .next_sibling()
            .and_downcast::<gtk::Button>()
            .unwrap();
        let sidebar_toggle = settings_button
            .next_sibling()
            .and_downcast::<gtk::ToggleButton>()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while window.profiles.width() == 0 {
            context.iteration(false);
            assert!(
                Instant::now() < deadline,
                "header controls must be laid out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let preview = window.picture.parent().unwrap();
        let bounds = |widget: &gtk::Widget| widget.compute_bounds(&owner).unwrap();
        let right = |widget: &gtk::Widget| {
            let bounds = bounds(widget);
            bounds.x() + bounds.width()
        };
        let assert_header_position = |docked: bool| {
            assert!(
                right(window.profiles.upcast_ref()) <= bounds(settings_button.upcast_ref()).x()
            );
            assert!(right(settings_button.upcast_ref()) <= bounds(sidebar_toggle.upcast_ref()).x());
            let gap = right(&preview) - right(sidebar_toggle.upcast_ref());
            let maximum_gap = if docked { 16. } else { 140. };
            assert!(
                (0. ..=maximum_gap).contains(&gap),
                "preview header gap: {gap}"
            );
        };
        let docked = window.split.shows_sidebar() && !window.split.is_collapsed();
        assert_header_position(docked);
        if docked {
            let docked_edge = right(&preview);
            sidebar_toggle.set_active(false);
            let until = Instant::now() + Duration::from_secs(5);
            while right(&preview) < right(window.split.upcast_ref()) - 1. {
                context.iteration(false);
                assert!(
                    Instant::now() < until,
                    "hiding the sidebar must expand the preview"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_header_position(false);
            sidebar_toggle.set_active(true);
            let until = Instant::now() + Duration::from_secs(5);
            while (right(&preview) - docked_edge).abs() > 1. {
                context.iteration(false);
                assert!(
                    Instant::now() < until,
                    "showing the sidebar must shrink the preview"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_header_position(true);
        }

        let dialog = &window.preferences.dialog;
        let frame_time = || {
            window
                .session
                .borrow()
                .as_ref()
                .unwrap()
                .capture
                .latest()
                .and_then(|sample| sample.buffer()?.pts())
                .unwrap()
        };
        let wait_for_open = |dialog: &adw::Dialog| {
            // Libadwaita 1.5 starts opening the dialog after its first two frame ticks.
            let frames = dialog.frame_clock().unwrap();
            let opened = frames.frame_counter() + 3;
            let deadline = Instant::now() + Duration::from_secs(5);
            while frames.frame_counter() < opened {
                context.iteration(false);
                assert!(
                    Instant::now() < deadline,
                    "the dialog must receive frame ticks"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let dismiss = |dialog: &adw::Dialog| {
            wait_for_open(dialog);
            dialog.force_close();
            let deadline = Instant::now() + Duration::from_secs(5);
            while owner.visible_dialog().is_some() || dialog.is_mapped() {
                context.iteration(false);
                assert!(Instant::now() < deadline, "the dialog must finish closing");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        for _ in 0..2 {
            settings_button.emit_clicked();
            assert_eq!(owner.visible_dialog().as_ref(), Some(dialog.upcast_ref()));
            assert_eq!(owner.dialogs().n_items(), 1);
            ActionRowExt::activate(&window.preferences.about);
            let about = owner.visible_dialog().and_downcast::<adw::AboutDialog>();
            let about = about.expect("the About row opens an About dialog");
            assert_eq!(about.version(), crate::VERSION);
            assert_eq!(about.website(), env!("CARGO_PKG_REPOSITORY"));
            let icons = gtk::IconTheme::for_display(&window.picture.display());
            assert!(icons.has_icon(&about.application_icon()));
            wait_for_open(about.upcast_ref());
            assert!(about.close());
            let deadline = Instant::now() + Duration::from_secs(5);
            while owner.visible_dialog().as_ref() != Some(dialog.upcast_ref()) {
                context.iteration(false);
                assert!(Instant::now() < deadline, "About must return to Settings");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(window.picture.is_mapped());
            let before = frame_time();
            let deadline = Instant::now() + Duration::from_secs(5);
            while frame_time() <= before {
                context.iteration(false);
                assert!(
                    Instant::now() < deadline,
                    "preview must keep receiving frames"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(dialog.close());
            let deadline = Instant::now() + Duration::from_secs(5);
            while dialog.is_mapped() {
                context.iteration(false);
                assert!(Instant::now() < deadline, "settings must close");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(owner.visible_dialog().is_none());
        }

        let actions = window.take_photo.parent().unwrap();
        assert_eq!(actions.parent(), Some(preview));
        assert_eq!(window.record.parent(), Some(actions.clone()));
        assert_eq!(
            (actions.halign(), actions.valign()),
            (gtk::Align::End, gtk::Align::End)
        );

        window.size.set_selected(0);
        wait_for_mode((640, 480), gst::Fraction::new(30, 1));
        window.rate.set_selected(0);
        wait_for_mode((640, 480), gst::Fraction::new(15, 1));
        assert!(window.settings.borrow().modified());
        assert!(window.profile_panel.quick_save.is_sensitive());
        window.profile_panel.quick_save.emit_clicked();
        assert!(!window.settings.borrow().modified());
        let stored = Settings::load(&settings_path)
            .unwrap()
            .profile()
            .mode
            .unwrap();
        assert_eq!((stored.size, stored.rate), ((640, 480), Some((15, 1))));

        let panel = &window.recording_panel;
        let select_label = |row: &adw::ComboRow, label: &str| {
            let model = row.model().and_downcast::<gtk::StringList>().unwrap();
            let index = (0..model.n_items())
                .find(|index| model.string(*index).as_deref() == Some(label))
                .unwrap_or_else(|| panic!("Missing {label}"));
            row.set_selected(index);
        };
        let mut with_sound = None;
        if Container::Matroska.available() && AudioCodec::Opus.encoder().is_some() {
            select_label(&panel.container, Container::Matroska.label());
            select_label(&panel.audio, AudioCodec::Opus.label());
            select_label(&panel.input, tr("Test tone"));
            let video = if VideoCodec::H265.encoder().is_some() {
                select_label(&panel.video, VideoCodec::H265.label());
                VideoCodec::H265
            } else {
                VideoCodec::Vp8
            };
            let input = panel.inputs.borrow().choices()[1].0.clone();
            assert!(matches!(input, AudioInput::Device(_)));
            with_sound = Some(Options {
                container: Container::Matroska,
                video,
                audio: Some(AudioCodec::Opus),
                input,
            });
        }
        select_label(&panel.photo, PhotoFormat::Jpeg.label());
        assert_eq!(
            Settings::load(&settings_path)
                .unwrap()
                .profile()
                .photo_format,
            PhotoFormat::Png
        );
        window.profile_panel.quick_save.emit_clicked();
        let mut settings = Settings::load(&settings_path).unwrap();
        assert_eq!(settings.profile().photo_format, PhotoFormat::Jpeg);
        let mut silent = settings.profile().clone();
        silent.name = "Silent".into();
        silent.recording = Options::default();
        silent.photo_format = PhotoFormat::Png;
        settings.profiles.push(silent);
        *window.settings.borrow_mut() = settings;
        window.sync_profile_picker();
        window.profiles.set_selected(1);
        assert!(!panel.input.is_sensitive());
        assert_eq!(
            selected(&panel.photo, &PhotoFormat::ALL),
            Some(PhotoFormat::Png)
        );
        assert_eq!(
            Settings::load(&settings_path).unwrap().profile().recording,
            Options::default()
        );
        window.profiles.set_selected(0);
        assert_eq!(
            selected(&panel.photo, &PhotoFormat::ALL),
            Some(PhotoFormat::Jpeg)
        );
        if let Some(options) = &with_sound {
            assert!(panel.input.is_sensitive());
            assert_eq!(panel.input.selected(), 1);
            assert_eq!(
                &Settings::load(&settings_path).unwrap().profile().recording,
                options
            );
        }
        wait_for_mode((640, 480), gst::Fraction::new(15, 1));

        {
            let mut settings = window.settings.borrow_mut();
            settings.photos = Some(directory.path().join("photos"));
            settings.videos = Some(directory.path().join("videos"));
            settings.prefix = "Microscope specimen".repeat(2);
        }
        window.start_recording();
        assert!(window.timer.is_visible());
        assert!(!panel.container.is_sensitive());
        assert!(!panel.audio.is_sensitive());
        assert!(!panel.input.is_sensitive());
        assert!(panel.photo.is_sensitive());
        window.photo();

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            context.iteration(false);
            let origin = gtk::graphene::Point::new(0., 0.);
            if let Some(toast) = window.preview_toasts.first_child()
                && toast.width() > 0
                && window.timer.width() > 0
                && let Some(toast_position) = toast.compute_point(&actions, &origin)
                && let Some(timer_position) = window.timer.compute_point(&actions, &origin)
            {
                let toast_center = toast_position.y() + toast.height() as f32 / 2.;
                let timer_center = timer_position.y() + window.timer.height() as f32 / 2.;
                if (toast_center - timer_center).abs() <= 1. {
                    assert!(toast_position.x() >= 0.);
                    assert!(toast_position.x() + toast.width() as f32 <= timer_position.x());
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "toast must align with the capture controls"
            );
            std::thread::sleep(Duration::from_millis(5));
        }

        let photo_bounds = window.take_photo.compute_bounds(&actions).unwrap();
        let record_bounds = window.record.compute_bounds(&actions).unwrap();
        assert!(photo_bounds.width() >= 64. && photo_bounds.height() >= 64.);
        assert!(record_bounds.width() >= 54. && record_bounds.height() >= 54.);
        let icon = window.take_photo.child().unwrap();
        assert_eq!((icon.width(), icon.height()), (28, 28));
        let photos = std::fs::read_dir(directory.path().join("photos")).unwrap();
        let path = photos.into_iter().next().unwrap().unwrap().path();
        assert_eq!(path.extension().unwrap(), "jpg");

        window.finish_recording();
        assert!(!panel.container.is_sensitive());
        let deadline = Instant::now() + Duration::from_secs(5);
        while window.finishing.get() {
            context.iteration(false);
            assert!(Instant::now() < deadline, "the test recording must finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        if let Some(options) = with_sound {
            assert!(panel.container.is_sensitive());
            assert!(panel.audio.is_sensitive());
            assert!(panel.input.is_sensitive());
            let files = std::fs::read_dir(directory.path().join("videos"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect::<Vec<_>>();
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].extension().unwrap(), options.container.extension());
        }
        window.set_cameras(vec![], false);
        assert!(window.session.borrow().is_none());
        assert!(!window.alternative.is_visible());
        let mut other = Camera::test();
        other.id = "other".into();
        other.label = "Other".into();
        window.set_cameras(vec![other.clone()], false);
        assert!(window.session.borrow().is_none());
        assert_eq!(window.camera.selected(), 0);
        assert!(window.alternative.is_visible());
        assert!(!window.settings.borrow().modified());
        window.set_cameras(vec![other.clone(), Camera::test()], false);
        assert_eq!(window.camera.selected(), 2);
        window.set_cameras(vec![other], false);
        window.alternative.set_selected(1);
        assert_eq!(
            window.settings.borrow().profile().camera.as_deref(),
            Some("other")
        );
        assert!(window.settings.borrow().modified());
        assert_eq!(
            Settings::load(&settings_path)
                .unwrap()
                .profile()
                .camera
                .as_deref(),
            Some("test")
        );
        window.profiles.set_selected(1);
        assert_eq!(window.profiles.selected(), 0);
        let alert = owner
            .visible_dialog()
            .unwrap()
            .downcast::<adw::AlertDialog>()
            .unwrap();
        dismiss(alert.upcast_ref());
        assert!(window.settings.borrow().modified());
        window.profile_panel.manage.emit_clicked();
        assert_eq!(
            owner.visible_dialog().as_ref(),
            Some(window.profile_panel.dialog.upcast_ref())
        );
        window.profile_panel.quick_save.emit_clicked();
        assert_eq!(
            Settings::load(&settings_path)
                .unwrap()
                .profile()
                .camera
                .as_deref(),
            Some("other")
        );
        window.exercise_profile_actions();
        dismiss(window.profile_panel.dialog.upcast_ref());
        window.set_cameras(vec![Camera::test()], true);
        assert_eq!(window.camera.selected(), 1);
        window.camera.set_selected(0);
        assert!(window.session.borrow().is_none());
        assert!(window.settings.borrow().modified());
        let previous = window.settings.borrow().active;
        window.owner.upgrade().unwrap().close();
        let alert = owner
            .visible_dialog()
            .unwrap()
            .downcast::<adw::AlertDialog>()
            .unwrap();
        dismiss(alert.upcast_ref());
        assert!(window.settings.borrow().modified());
        assert_eq!(window.settings.borrow().active, previous);
        window.profile_panel.quick_save.emit_clicked();
        assert!(
            Settings::load(&settings_path)
                .unwrap()
                .profile()
                .camera
                .is_none()
        );
        for response in ["discard", "save"] {
            window.camera.set_selected(1);
            assert!(window.settings.borrow().modified());
            window.profiles.set_selected(0);
            let prompt = owner
                .visible_dialog()
                .unwrap()
                .downcast::<adw::AlertDialog>()
                .unwrap();
            prompt.set_close_response(response);
            dismiss(prompt.upcast_ref());
            let saved = Settings::load(&settings_path).unwrap();
            assert_eq!(saved.active, 0);
            assert_eq!(
                saved.profiles[previous].camera.is_some(),
                response == "save"
            );
            assert!(!window.settings.borrow().modified());
            window.profiles.set_selected(previous as u32);
        }
        // A failed save must leave the editable copy and the current picker intact.
        let backup = directory.path().join("saved.json");
        std::fs::rename(&settings_path, &backup).unwrap();
        std::fs::create_dir(&settings_path).unwrap();
        window.camera.set_selected(0);
        window.profile_panel.quick_save.emit_clicked();
        assert!(window.settings.borrow().modified());
        assert!(window.profile_panel.quick_save.is_sensitive());
        assert_eq!(window.profiles.selected() as usize, previous);
        std::fs::remove_dir(&settings_path).unwrap();
        std::fs::rename(backup, &settings_path).unwrap();
        window.profile_panel.quick_save.emit_clicked();
        assert!(!window.settings.borrow().modified());
        window.owner.upgrade().unwrap().close();
    }
}
