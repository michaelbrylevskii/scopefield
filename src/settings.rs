use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::camera::Mode;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_label: Option<String>,
    pub mode: Option<Mode>,
    pub controls: BTreeMap<u32, i64>,
    pub shutter: crate::shutter::Shutter,
    pub recording: crate::recording::options::Options,
    pub photo_format: PhotoFormat,
}

impl Profile {
    pub fn camera_title(&self) -> Option<String> {
        let id = self.camera.as_deref()?;
        if id == "test" {
            return Some(crate::i18n::tr("Test pattern").into());
        }
        if let Some((_, title)) = id.split_once('#')
            && !id.starts_with("/dev/v4l/by-id/")
        {
            return Some(title.to_string());
        }
        self.camera_label.clone().or_else(|| {
            let name = id
                .strip_prefix("/dev/v4l/by-id/")?
                .split("-video-index")
                .next()?;
            Some(name.trim_start_matches("usb-").replace('_', " "))
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    pub active: usize,
    pub profiles: Vec<Profile>,
    #[serde(skip)]
    pub(crate) draft: Option<Profile>,
    pub photos: Option<PathBuf>,
    pub videos: Option<PathBuf>,
    pub naming: Naming,
    pub photo_delay: PhotoDelay,
    pub prefix: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: Language::System,
            active: 0,
            profiles: vec![Profile {
                name: "Default".into(),
                ..Profile::default()
            }],
            draft: None,
            photos: None,
            videos: None,
            naming: Naming::Date,
            photo_delay: PhotoDelay::Off,
            prefix: "Scopefield".into(),
        }
    }
}

impl Settings {
    pub fn profile(&self) -> &Profile {
        self.draft.as_ref().unwrap_or(&self.profiles[self.active])
    }

    pub fn profile_mut(&mut self) -> &mut Profile {
        self.draft
            .get_or_insert_with(|| self.profiles[self.active].clone())
    }

    pub fn modified(&self) -> bool {
        self.profile() != &self.profiles[self.active]
    }

    pub fn commit_profile(&mut self) {
        if let Some(draft) = self.draft.take() {
            self.profiles[self.active] = draft;
        }
    }

    pub fn select_profile(&mut self, index: usize) {
        self.draft = None;
        self.active = index;
    }

    pub fn path() -> PathBuf {
        glib::user_config_dir()
            .join("scopefield")
            .join("settings.json")
    }

    pub fn load(path: &Path) -> Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error).context("Cannot read settings"),
        };
        let mut settings: Self =
            serde_json::from_reader(io::BufReader::new(file)).context("Cannot read settings")?;
        if settings.profiles.is_empty() {
            settings.profiles = Self::default().profiles;
        }
        settings.active = settings.active.min(settings.profiles.len() - 1);
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let directory = path.parent().context("Settings path has no directory")?;
        fs::create_dir_all(directory)?;
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut temp, self)?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn apply(self) {
        let scheme = match self {
            Self::System => adw::ColorScheme::Default,
            Self::Light => adw::ColorScheme::ForceLight,
            Self::Dark => adw::ColorScheme::ForceDark,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Language {
    System,
    English,
    Russian,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Naming {
    Date,
    Profile,
    Counter,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum PhotoFormat {
    #[default]
    Png,
    Jpeg,
}

impl PhotoFormat {
    pub const ALL: [Self; 2] = [Self::Png, Self::Jpeg];

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PhotoDelay {
    Off,
    TwoSeconds,
    FiveSeconds,
}

impl PhotoDelay {
    pub fn seconds(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::TwoSeconds => 2,
            Self::FiveSeconds => 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Pixel;

    #[test]
    fn global_preferences_never_write_profile_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::default();
        let original = settings.profile().clone();
        settings.profile_mut().camera = Some("microscope".into());
        settings.profile_mut().controls.insert(5, 26);
        settings.profile_mut().photo_format = PhotoFormat::Jpeg;
        settings.profile_mut().shutter.long = crate::shutter::Action::Off;
        settings.theme = Theme::Dark;
        assert!(settings.modified());
        settings.save(&path).unwrap();
        let disk = Settings::load(&path).unwrap();
        assert_eq!(disk.profile(), &original);
        assert_eq!(disk.theme, Theme::Dark);
        let edited = settings.profile().clone();
        settings.commit_profile();
        assert!(!settings.modified());
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap().profile(), &edited);
    }

    #[test]
    fn draft_can_be_reverted_or_saved_as_a_separate_profile() {
        let mut settings = Settings::default();
        settings.profile_mut().photo_format = PhotoFormat::Jpeg;
        assert!(settings.modified());
        settings.profile_mut().photo_format = PhotoFormat::Png;
        assert!(!settings.modified());
        settings.profile_mut().camera = Some("other".into());
        let mut copy = settings.profile().clone();
        copy.name = "Test".into();
        settings.profiles.push(copy);
        settings.select_profile(1);
        assert!(!settings.modified());
        assert_eq!(settings.profile().camera.as_deref(), Some("other"));
        settings.select_profile(0);
        assert_eq!(settings.profile().camera, None);
    }

    #[test]
    fn restores_the_selected_profile_and_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::default();
        settings.profiles.push(Profile {
            name: "Macro".into(),
            camera: Some("camera-id".into()),
            camera_label: Some("USB microscope".into()),
            mode: Some(Mode {
                size: (1600, 1200),
                rate: Some((30_000, 1001)),
                pixel: Pixel::Mjpeg,
            }),
            controls: BTreeMap::from([(17, 20)]),
            shutter: crate::shutter::Shutter {
                single: crate::shutter::Action::ToggleVideo,
                ..crate::shutter::Shutter::default()
            },
            recording: crate::recording::options::Options {
                container: crate::recording::options::Container::Mp4,
                video: crate::recording::options::VideoCodec::H265,
                audio: Some(crate::recording::options::AudioCodec::Aac),
                input: crate::recording::options::AudioInput::Device("audio-id".into()),
            },
            photo_format: PhotoFormat::Jpeg,
        });
        settings.active = 1;
        settings.photos = Some(dir.path().join("photos"));
        settings.language = Language::Russian;
        settings.theme = Theme::Dark;
        settings.photo_delay = PhotoDelay::TwoSeconds;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
    }

    #[test]
    fn settings_supply_defaults_for_missing_fields_and_invalid_profile_index() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"active":10,"profiles":[]}"#).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        fs::write(&path, r#"{"profiles":[{"name":"Old profile"}]}"#).unwrap();
        let old = Settings::load(&path).unwrap();
        assert_eq!(old.profile().name, "Old profile");
        assert_eq!(old.profile().recording, Default::default());
        assert_eq!(old.profile().photo_format, PhotoFormat::Png);
    }
}
