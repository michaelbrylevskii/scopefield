use super::*;
use crate::{
    recording::{
        audio::Inputs,
        options::{AudioCodec, AudioInput, Container},
    },
    settings::{PhotoFormat, Profile},
};

pub(super) struct RecordingPanel {
    pub group: adw::PreferencesGroup,
    pub inputs: RefCell<Inputs>,
    pub photo: adw::ComboRow,
    pub container: adw::ComboRow,
    pub video: adw::ComboRow,
    pub audio: adw::ComboRow,
    pub input: adw::ComboRow,
    updating: Cell<bool>,
}

impl RecordingPanel {
    pub fn new(test_source: bool) -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(tr("Photo and video"))
            .build();
        let photo = adw::ComboRow::builder().title(tr("Photo format")).build();
        let container = adw::ComboRow::builder().title(tr("Video format")).build();
        let video = adw::ComboRow::builder().title(tr("Video codec")).build();
        let audio = adw::ComboRow::builder().title(tr("Audio codec")).build();
        let input = adw::ComboRow::builder().title(tr("Audio input")).build();
        for row in [&photo, &container, &video, &audio, &input] {
            group.add(row);
        }
        Self {
            group,
            inputs: RefCell::new(Inputs::new(test_source)),
            photo,
            container,
            video,
            audio,
            input,
            updating: Cell::new(false),
        }
    }

    pub fn sync(&self, profile: &Profile, locked: bool) {
        self.updating.set(true);
        fill(
            &self.photo,
            PhotoFormat::ALL
                .into_iter()
                .map(|format| format.label().into()),
            position(&PhotoFormat::ALL, Some(profile.photo_format)),
        );
        let options = &profile.recording;
        fill_choice(
            &self.container,
            containers().map(|value| (value, value.label().into())),
            &options.container,
            options.container.label(),
            locked,
        );
        fill_choice(
            &self.video,
            options
                .container
                .video_codecs()
                .map(|value| (value, value.label().into())),
            &options.video,
            options.video.label(),
            locked,
        );
        fill_choice(
            &self.audio,
            audio_codecs(options.container).map(|value| (value, audio_label(value).into())),
            &options.audio,
            audio_label(options.audio),
            locked,
        );
        fill_choice(
            &self.input,
            self.inputs.borrow().choices().iter().cloned(),
            &options.input,
            match options.input {
                AudioInput::System => tr("System default input"),
                AudioInput::Device(_) => tr("Saved audio input"),
            },
            locked || options.audio.is_none(),
        );
        self.updating.set(false);
    }

    pub fn connect(&self, window: &Rc<Window>) {
        let weak = Rc::downgrade(window);
        self.photo.connect_selected_notify(move |row| {
            let Some(window) = weak
                .upgrade()
                .filter(|window| !window.recording_panel.updating.get())
            else {
                return;
            };
            let previous = window.settings.borrow().profile().photo_format;
            if let Some(format) =
                selected(row, &PhotoFormat::ALL).filter(|&format| format != previous)
            {
                window.edit_profile(|profile| profile.photo_format = format);
            }
        });
        for (row, choice) in [
            (&self.container, Choice::Container),
            (&self.video, Choice::Video),
            (&self.audio, Choice::Audio),
            (&self.input, Choice::Input),
        ] {
            let weak = Rc::downgrade(window);
            row.connect_selected_notify(move |row| {
                if let Some(window) = weak.upgrade()
                    && !window.recording_panel.updating.get()
                    && !window.camera_locked()
                {
                    window.change_recording_option(choice, row.selected() as usize);
                }
            });
        }
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Container,
    Video,
    Audio,
    Input,
}

impl Window {
    fn change_recording_option(&self, choice: Choice, index: usize) {
        let mut options = self.settings.borrow().profile().recording.clone();
        match choice {
            Choice::Container => {
                if let Some(value) = containers()
                    .nth(index)
                    .filter(|value| *value != options.container)
                {
                    options.select_container(value);
                }
            }
            Choice::Video => {
                if let Some(value) = options.container.video_codecs().nth(index) {
                    options.video = value;
                }
            }
            Choice::Audio => {
                if let Some(value) = audio_codecs(options.container).nth(index) {
                    options.audio = value;
                }
            }
            Choice::Input => {
                if let Some((value, _)) = self.recording_panel.inputs.borrow().choices().get(index)
                {
                    options.input = value.clone();
                }
            }
        }
        if options != self.settings.borrow().profile().recording {
            self.edit_profile(|profile| profile.recording = options);
            self.sync_recording_panel();
        }
    }

    pub(super) fn refresh_audio_inputs(&self) {
        self.recording_panel.inputs.borrow_mut().refresh();
        self.sync_recording_panel();
    }

    pub(super) fn sync_recording_panel(&self) {
        self.recording_panel
            .sync(self.settings.borrow().profile(), self.camera_locked());
    }
}

fn containers() -> impl Iterator<Item = Container> {
    Container::ALL
        .into_iter()
        .filter(|format| format.available())
}

fn audio_codecs(container: Container) -> impl Iterator<Item = Option<AudioCodec>> {
    std::iter::once(None).chain(container.audio_codecs().map(Some))
}

fn audio_label(codec: Option<AudioCodec>) -> &'static str {
    codec.map_or_else(|| tr("No audio"), AudioCodec::label)
}

fn fill_choice<T: PartialEq>(
    row: &adw::ComboRow,
    choices: impl Iterator<Item = (T, String)>,
    active: &T,
    missing_label: &str,
    locked: bool,
) {
    let mut index = None;
    let mut labels = choices
        .enumerate()
        .map(|(i, (value, label))| {
            if &value == active {
                index = Some(i);
            }
            label
        })
        .collect::<Vec<_>>();
    let can_change = !locked && (labels.len() > 1 || (labels.len() == 1 && index.is_none()));
    if index.is_none() {
        index = Some(labels.len());
        labels.push(format!("{missing_label} · {}", tr("Unavailable")));
    }
    fill(row, labels.into_iter(), index);
    row.set_sensitive(can_change);
}
