use super::*;
use crate::shutter::{Action, Command, Devices, Gesture};
use std::{path::PathBuf, time::Instant};

const SHORT_ACTIONS: [Action; 3] = [Action::Off, Action::Photo, Action::ToggleVideo];
const LONG_ACTIONS: [Action; 4] = [
    Action::Off,
    Action::Photo,
    Action::ToggleVideo,
    Action::WhileHeld,
];

#[derive(Default)]
pub(super) struct ShutterState {
    devices: Devices,
    video: Option<PathBuf>,
    gesture: Gesture,
    learning: Option<Instant>,
    hold_recording: Option<Instant>,
}

pub(super) struct ShutterPanel {
    pub(super) group: adw::PreferencesGroup,
    status: adw::ActionRow,
    learn: gtk::Button,
    reset: gtk::Button,
    single: adw::ComboRow,
    double: adw::ComboRow,
    long: adw::ComboRow,
}

impl ShutterPanel {
    pub(super) fn new() -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(tr("Shutter"))
            .build();
        let status = adw::ActionRow::builder().title(tr("Cable button")).build();
        let learn = gtk::Button::builder()
            .label(tr("Detect"))
            .valign(gtk::Align::Center)
            .build();
        let reset = gtk::Button::builder()
            .icon_name("edit-undo-symbolic")
            .tooltip_text(tr("Use standard camera button"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        status.add_suffix(&learn);
        status.add_suffix(&reset);
        let single = action_row(tr("Single press"), &SHORT_ACTIONS);
        let double = action_row(tr("Double press"), &SHORT_ACTIONS);
        let long = action_row(tr("Hold"), &LONG_ACTIONS);
        group.add(&status);
        for row in [&single, &double, &long] {
            group.add(row);
        }
        Self {
            group,
            status,
            learn,
            reset,
            single,
            double,
            long,
        }
    }

    pub(super) fn connect(&self, window: &Rc<Window>) {
        for (row, kind) in [
            (&self.single, GestureKind::Single),
            (&self.double, GestureKind::Double),
            (&self.long, GestureKind::Long),
        ] {
            let weak = Rc::downgrade(window);
            row.connect_selected_notify(move |row| {
                if let Some(window) = weak.upgrade().filter(|window| !window.updating.get()) {
                    let actions = if matches!(kind, GestureKind::Long) {
                        LONG_ACTIONS.as_slice()
                    } else {
                        SHORT_ACTIONS.as_slice()
                    };
                    if let Some(action) = selected(row, actions) {
                        window.reset_shutter_gesture();
                        window.mutate_settings(|settings| {
                            let bindings = &mut settings.profile_mut().shutter;
                            match kind {
                                GestureKind::Single => bindings.single = action,
                                GestureKind::Double => bindings.double = action,
                                GestureKind::Long => bindings.long = action,
                            }
                        });
                    }
                }
            });
        }
        let weak = Rc::downgrade(window);
        self.learn.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                let mut state = window.shutter.borrow_mut();
                state.learning = if state.learning.is_some() {
                    None
                } else {
                    Some(Instant::now() + Duration::from_secs(10))
                };
                state.gesture = Gesture::default();
                drop(state);
                window.sync_shutter_panel();
            }
        });
        let weak = Rc::downgrade(window);
        self.reset.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.reset_shutter_gesture();
                window.mutate_settings(|settings| settings.profile_mut().shutter.button = None);
                window.sync_shutter_panel();
            }
        });

        if window.test_source
            && let Some(owner) = window.owner.upgrade()
        {
            let controller = gtk::EventControllerKey::new();
            controller.set_propagation_phase(gtk::PropagationPhase::Capture);
            let weak = Rc::downgrade(window);
            controller.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::F9 {
                    if let Some(window) = weak.upgrade() {
                        window.mock_shutter(true);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            let weak = Rc::downgrade(window);
            controller.connect_key_released(move |_, key, _, _| {
                if key == gtk::gdk::Key::F9
                    && let Some(window) = weak.upgrade()
                {
                    window.mock_shutter(false);
                }
            });
            owner.add_controller(controller);
        }

        let weak = Rc::downgrade(window);
        glib::timeout_add_local(Duration::from_millis(25), move || {
            let Some(window) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            window.poll_shutter();
            glib::ControlFlow::Continue
        });
    }
}

#[derive(Clone, Copy)]
enum GestureKind {
    Single,
    Double,
    Long,
}

impl Window {
    pub(super) fn arm_shutter(self: &Rc<Self>, camera: Option<&Camera>) {
        self.reset_shutter_gesture();
        let video = camera.and_then(|camera| camera.device.clone());
        let mut state = self.shutter.borrow_mut();
        state.devices = video.as_deref().map(Devices::open).unwrap_or_default();
        state.video = video;
        state.learning = None;
        drop(state);
        self.sync_shutter_panel();
    }

    pub(super) fn refresh_shutter(&self) {
        let settings = self.settings.borrow();
        let mut state = self.shutter.borrow_mut();
        if state.learning.is_none()
            && !state
                .devices
                .has_binding(settings.profile().shutter.button.as_ref())
            && let Some(video) = &state.video
        {
            state.devices = Devices::open(video);
            drop(state);
            drop(settings);
            self.sync_shutter_panel();
        }
    }

    pub(super) fn sync_shutter_panel(&self) {
        let panel = &self.shutter_panel;
        let settings = self.settings.borrow();
        let bindings = &settings.profile().shutter;
        let state = self.shutter.borrow();
        let phase = if self.test_source {
            "F9 simulates the cable button"
        } else if state.video.is_none() {
            "Select a USB camera"
        } else if state.learning.is_some() {
            "Press the button on the cable"
        } else if state.devices.has_binding(bindings.button.as_ref()) {
            "Button ready"
        } else if state.devices.permission_denied {
            "Access to the camera input device is denied"
        } else if state.devices.has_buttons() {
            "Detect the button to bind it"
        } else {
            "No button found for this camera"
        };
        panel.status.set_subtitle(tr(phase));
        let locked = self.camera_locked();
        panel
            .learn
            .set_sensitive(!locked && state.devices.has_buttons());
        panel.learn.set_label(tr(if state.learning.is_some() {
            "Cancel"
        } else {
            "Detect"
        }));
        panel
            .reset
            .set_sensitive(!locked && bindings.button.is_some());
        let updating = self.updating.replace(true);
        for (row, index) in [
            (
                &panel.single,
                position(&SHORT_ACTIONS, Some(bindings.single)),
            ),
            (
                &panel.double,
                position(&SHORT_ACTIONS, Some(bindings.double)),
            ),
            (&panel.long, position(&LONG_ACTIONS, Some(bindings.long))),
        ] {
            row.set_selected(index.unwrap_or_default() as u32);
            row.set_sensitive(!locked);
        }
        self.updating.set(updating);
    }

    fn poll_shutter(self: &Rc<Self>) {
        let config = self.settings.borrow().profile().shutter.clone();
        let mut state = self.shutter.borrow_mut();
        let learning = state.learning.is_some();
        let (events, disconnected) = state.devices.events(config.button.as_ref(), learning);
        let now = Instant::now();
        if learning {
            let learned = events.into_iter().find(|edge| edge.pressed);
            let expired = state.learning.is_some_and(|until| now >= until);
            if learned.is_some() || expired {
                state.learning = None;
                drop(state);
                if let Some(edge) = learned {
                    self.mutate_settings(|settings| {
                        settings.profile_mut().shutter.button = Some(edge.button)
                    });
                } else {
                    self.toast(tr("No button press detected"));
                }
                self.sync_shutter_panel();
            }
            return;
        }
        if disconnected {
            drop(state);
            self.reset_shutter_gesture();
            self.sync_shutter_panel();
            return;
        }
        let mut commands = Vec::new();
        for event in events {
            commands.extend(state.gesture.edge(event.at, event.pressed, &config));
        }
        commands.extend(state.gesture.tick(now, &config));
        drop(state);
        self.shutter_commands(commands);
    }

    fn mock_shutter(self: &Rc<Self>, pressed: bool) {
        let config = self.settings.borrow().profile().shutter.clone();
        let commands = self
            .shutter
            .borrow_mut()
            .gesture
            .edge(Instant::now(), pressed, &config);
        self.shutter_commands(commands);
    }

    fn reset_shutter_gesture(self: &Rc<Self>) {
        self.shutter.borrow_mut().gesture = Gesture::default();
        self.shutter_commands([Command::Released]);
    }

    fn shutter_commands(self: &Rc<Self>, commands: impl IntoIterator<Item = Command>) {
        for command in commands {
            match command {
                Command::Run(Action::Photo) => self.photo(),
                Command::Run(Action::ToggleVideo) if self.record.is_sensitive() => {
                    if self.recording.borrow().is_some() {
                        self.finish_recording();
                    } else {
                        self.start_recording();
                    }
                }
                Command::Run(Action::WhileHeld)
                    if self.record.is_sensitive() && self.recording.borrow().is_none() =>
                {
                    self.start_recording();
                    self.shutter.borrow_mut().hold_recording = self
                        .recording
                        .borrow()
                        .as_ref()
                        .map(|recording| recording.started);
                }
                Command::Released => {
                    let held = self.shutter.borrow_mut().hold_recording.take();
                    if held.is_some()
                        && held
                            == self
                                .recording
                                .borrow()
                                .as_ref()
                                .map(|recording| recording.started)
                    {
                        self.finish_recording();
                    }
                }
                _ => {}
            }
        }
    }
}

fn action_row(title: &str, actions: &[Action]) -> adw::ComboRow {
    let labels = actions
        .iter()
        .map(|action| tr(action_label(*action)))
        .collect::<Vec<_>>();
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&labels))
        .build()
}

fn action_label(action: Action) -> &'static str {
    match action {
        Action::Off => "Off",
        Action::Photo => "Take photo",
        Action::ToggleVideo => "Start or stop recording",
        Action::WhileHeld => "Record while held",
    }
}
