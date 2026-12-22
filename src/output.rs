use std::{fs, io, path::PathBuf};

use anyhow::{Context, Result};
use gst::glib;

use crate::settings::{Naming, PhotoFormat, Settings};

#[derive(Clone, Copy)]
pub enum Media {
    Photo,
    Video,
}

impl Media {
    fn extension(self, settings: &Settings) -> &'static str {
        match self {
            Self::Photo => settings.profile().photo_format.extension(),
            Self::Video => settings.profile().recording.container.extension(),
        }
    }

    pub fn directory(self, settings: &Settings) -> PathBuf {
        let (custom, location) = match self {
            Self::Photo => (&settings.photos, glib::UserDirectory::Pictures),
            Self::Video => (&settings.videos, glib::UserDirectory::Videos),
        };
        custom.clone().unwrap_or_else(|| {
            glib::user_special_dir(location)
                .unwrap_or_else(glib::home_dir)
                .join("Scopefield")
        })
    }
}

pub struct FileTarget {
    directory: PathBuf,
    stem: String,
    extension: &'static str,
    numbered: bool,
}

impl FileTarget {
    pub fn new(settings: &Settings, media: Media) -> Result<Self> {
        let stamp = glib::DateTime::now_local()?.format("%Y-%m-%d_%H-%M-%S")?;
        let prefix = safe_component(&settings.prefix, "Scopefield");
        let stem = match settings.naming {
            Naming::Date => format!("{prefix}_{stamp}"),
            Naming::Profile => {
                let profile = safe_component(&settings.profile().name, "Profile");
                format!("{prefix}_{profile}_{stamp}")
            }
            Naming::Counter => prefix,
        };
        Ok(Self {
            directory: media.directory(settings),
            stem,
            extension: media.extension(settings),
            numbered: settings.naming == Naming::Counter,
        })
    }

    fn filename(&self, count: u64) -> String {
        if self.numbered || count > 1 {
            format!("{}_{count:03}.{}", self.stem, self.extension)
        } else {
            format!("{}.{}", self.stem, self.extension)
        }
    }

    pub fn preview(&self) -> String {
        self.filename(1)
    }

    pub fn create_temp(&self) -> Result<tempfile::NamedTempFile> {
        fs::create_dir_all(&self.directory).context("Cannot create the output folder")?;
        Ok(tempfile::NamedTempFile::with_prefix_in(
            ".scopefield-",
            &self.directory,
        )?)
    }

    pub fn commit(&self, mut temp: tempfile::NamedTempFile) -> io::Result<PathBuf> {
        for count in 1..=u64::MAX {
            let path = self.directory.join(self.filename(count));
            match temp.persist_noclobber(&path) {
                Ok(_) => return Ok(path),
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                    temp = error.file
                }
                Err(error) => return Err(error.error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "No free capture filename",
        ))
    }

    #[cfg(test)]
    fn test(directory: &std::path::Path, stem: &str, media: Media) -> Self {
        Self {
            directory: directory.to_owned(),
            stem: stem.into(),
            extension: media.extension(&Settings::default()),
            numbered: false,
        }
    }
}

pub fn save_photo(
    sample: &gst::Sample,
    target: &FileTarget,
    format: PhotoFormat,
) -> Result<PathBuf> {
    let mut temp = target.create_temp()?;
    crate::capture::write_photo(sample, format, &mut temp)?;
    Ok(target.commit(temp)?)
}

fn safe_component(value: &str, fallback: &str) -> String {
    let safe = value
        .chars()
        .take(32)
        .map(|ch| match ch {
            '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect::<String>();
    let safe = safe.trim_matches(|ch: char| ch.is_whitespace() || ch == '.');
    if safe.is_empty() {
        fallback.into()
    } else {
        safe.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_file_never_replaces_an_existing_one() {
        let directory = tempfile::tempdir().unwrap();
        let target = FileTarget::test(directory.path(), "sample", Media::Photo);
        let old = directory.path().join("sample.png");
        fs::write(&old, b"previous").unwrap();
        let temp = target.create_temp().unwrap();
        fs::write(temp.path(), b"new").unwrap();
        let new = target.commit(temp).unwrap();
        assert_eq!(new, directory.path().join("sample_002.png"));
        assert_eq!(fs::read(&old).unwrap(), b"previous");
        assert_eq!(fs::read(&new).unwrap(), b"new");
    }

    #[test]
    fn filename_templates_stay_inside_the_output_folder() {
        let mut settings = Settings {
            prefix: "../Образец".into(),
            naming: Naming::Counter,
            ..Settings::default()
        };
        let target = FileTarget::new(&settings, Media::Photo).unwrap();
        assert_eq!(target.preview(), "_Образец_001.png");
        settings.naming = Naming::Profile;
        settings.profile_mut().name = "a/b".into();
        let target = FileTarget::new(&settings, Media::Video).unwrap();
        assert!(target.preview().starts_with("_Образец_a_b_"));
        assert!(target.preview().ends_with(".webm"));
    }
}
