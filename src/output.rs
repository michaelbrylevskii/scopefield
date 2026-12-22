use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use gst::glib;

pub fn photos_directory() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Pictures)
        .unwrap_or_else(glib::home_dir)
        .join("Scopefield")
}

pub fn videos_directory() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Videos)
        .unwrap_or_else(glib::home_dir)
        .join("Scopefield")
}

pub fn default_stem() -> Result<String> {
    let stamp = glib::DateTime::now_local()?.format("%Y-%m-%d_%H-%M-%S")?;
    Ok(format!("Scopefield_{stamp}"))
}

pub fn save_photo(sample: &gst::Sample, directory: &Path) -> Result<PathBuf> {
    fs::create_dir_all(directory).context("Cannot create the photo folder")?;
    let stem = default_stem()?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    crate::capture::write_png(sample, &mut temp)?;
    Ok(persist_unique(temp, directory, &stem, "png")?)
}

pub fn persist_unique(
    mut temp: tempfile::NamedTempFile,
    directory: &Path,
    stem: &str,
    extension: &str,
) -> io::Result<PathBuf> {
    for count in 1.. {
        let name = if count == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}_{count}.{extension}")
        };
        let path = directory.join(name);
        match temp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => temp = error.file,
            Err(error) => return Err(error.error),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_file_never_replaces_an_existing_one() {
        let directory = tempfile::tempdir().unwrap();
        let old = directory.path().join("sample.png");
        fs::write(&old, b"previous").unwrap();
        let temp = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        fs::write(temp.path(), b"new").unwrap();
        let new = persist_unique(temp, directory.path(), "sample", "png").unwrap();
        assert_eq!(new, directory.path().join("sample_2.png"));
        assert_eq!(fs::read(&old).unwrap(), b"previous");
        assert_eq!(fs::read(&new).unwrap(), b"new");
    }
}
