use super::*;
use crate::{
    i18n::tr,
    output::{FileTarget, Media},
    settings::{Language, Naming, PhotoDelay, Theme},
};

pub(super) struct Preferences {
    pub(super) dialog: adw::PreferencesDialog,
    #[cfg(test)]
    pub(super) about: adw::ActionRow,
    theme: adw::ComboRow,
    language: adw::ComboRow,
    naming: adw::ComboRow,
    photo_delay: adw::ComboRow,
    prefix: adw::EntryRow,
    photo_folder: adw::ActionRow,
    video_folder: adw::ActionRow,
    photo_choose: gtk::Button,
    video_choose: gtk::Button,
    photo_reset: gtk::Button,
    video_reset: gtk::Button,
    preview: adw::ActionRow,
}

const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
const LANGUAGES: [Language; 3] = [Language::System, Language::English, Language::Russian];
const NAMES: [Naming; 3] = [Naming::Date, Naming::Profile, Naming::Counter];
const PHOTO_DELAYS: [PhotoDelay; 3] = [
    PhotoDelay::Off,
    PhotoDelay::TwoSeconds,
    PhotoDelay::FiveSeconds,
];

impl Preferences {
    pub(super) fn new(settings: &Settings) -> Self {
        let dialog = adw::PreferencesDialog::builder()
            .title(tr("Settings"))
            .search_enabled(false)
            .build();
        let page = adw::PreferencesPage::new();
        let appearance = adw::PreferencesGroup::builder()
            .title(tr("Appearance"))
            .build();
        let theme = choice(
            tr("Theme"),
            &[tr("System"), tr("Light"), tr("Dark")],
            position(&THEMES, Some(settings.theme)),
        );
        appearance.add(&theme);
        let language = choice(
            tr("Language"),
            &[tr("System"), "English", "Русский"],
            position(&LANGUAGES, Some(settings.language)),
        );
        language.set_subtitle(tr("Applies the next time you open Scopefield"));
        appearance.add(&language);
        page.add(&appearance);

        let output = adw::PreferencesGroup::builder()
            .title(tr("Capture files"))
            .build();
        let (photo_folder, photo_choose, photo_reset) = folder_row(tr("Photo folder"));
        let (video_folder, video_choose, video_reset) = folder_row(tr("Video folder"));
        output.add(&photo_folder);
        output.add(&video_folder);
        let naming = choice(
            tr("File naming"),
            &[tr("Date and time"), tr("Profile and date"), tr("Counter")],
            position(&NAMES, Some(settings.naming)),
        );
        output.add(&naming);
        let photo_delay = choice(
            tr("Photo delay"),
            &[tr("Off"), tr("2 seconds"), tr("5 seconds")],
            position(&PHOTO_DELAYS, Some(settings.photo_delay)),
        );
        output.add(&photo_delay);
        let prefix = adw::EntryRow::builder()
            .title(tr("File prefix"))
            .text(&settings.prefix)
            .show_apply_button(true)
            .build();
        output.add(&prefix);
        let preview = adw::ActionRow::builder()
            .title(tr("Example filename"))
            .build();
        output.add(&preview);
        page.add(&output);

        let app = adw::PreferencesGroup::new();
        let about = adw::ActionRow::builder()
            .title(tr("About Scopefield"))
            .activatable(true)
            .build();
        about.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        about.connect_activated(|row| about_dialog().present(Some(row)));
        app.add(&about);
        page.add(&app);
        dialog.add(&page);
        Self {
            dialog,
            #[cfg(test)]
            about,
            theme,
            language,
            naming,
            photo_delay,
            prefix,
            photo_folder,
            video_folder,
            photo_choose,
            video_choose,
            photo_reset,
            video_reset,
            preview,
        }
    }

    pub(super) fn sync(&self, settings: &Settings) {
        self.photo_folder
            .set_subtitle(&Media::Photo.directory(settings).to_string_lossy());
        self.video_folder
            .set_subtitle(&Media::Video.directory(settings).to_string_lossy());
        self.photo_reset.set_sensitive(settings.photos.is_some());
        self.video_reset.set_sensitive(settings.videos.is_some());
        if let Ok(target) = FileTarget::new(settings, Media::Photo) {
            self.preview.set_subtitle(&target.preview());
        }
    }

    pub(super) fn connect(&self, window: &Rc<Window>) {
        let weak = Rc::downgrade(window);
        self.theme.connect_selected_notify(move |row| {
            if let Some(window) = weak.upgrade()
                && let Some(theme) = selected(row, &THEMES)
            {
                theme.apply();
                window.mutate_settings(|settings| settings.theme = theme);
            }
        });
        let weak = Rc::downgrade(window);
        self.language.connect_selected_notify(move |row| {
            if let Some(window) = weak.upgrade()
                && let Some(language) = selected(row, &LANGUAGES)
            {
                window.mutate_settings(|settings| settings.language = language);
            }
        });
        let weak = Rc::downgrade(window);
        self.naming.connect_selected_notify(move |row| {
            if let Some(window) = weak.upgrade()
                && let Some(naming) = selected(row, &NAMES)
            {
                window.mutate_settings(|settings| settings.naming = naming);
            }
        });
        let weak = Rc::downgrade(window);
        self.photo_delay.connect_selected_notify(move |row| {
            if let Some(window) = weak.upgrade()
                && let Some(delay) = selected(row, &PHOTO_DELAYS)
            {
                window.cancel_delayed_photo();
                window.mutate_settings(|settings| settings.photo_delay = delay);
            }
        });
        let weak = Rc::downgrade(window);
        self.prefix.connect_apply(move |entry| {
            if let Some(window) = weak.upgrade() {
                window.mutate_settings(|settings| {
                    settings.prefix = entry.text().trim().chars().take(32).collect()
                });
            }
        });

        for (media, choose, reset) in [
            (Media::Photo, &self.photo_choose, &self.photo_reset),
            (Media::Video, &self.video_choose, &self.video_reset),
        ] {
            let weak = Rc::downgrade(window);
            reset.connect_clicked(move |_| {
                if let Some(window) = weak.upgrade() {
                    window.set_folder(media, None);
                }
            });
            let weak = Rc::downgrade(window);
            choose.connect_clicked(move |_| {
                let Some(window) = weak.upgrade() else {
                    return;
                };
                let Some(owner) = window.owner.upgrade() else {
                    return;
                };
                let dialog = gtk::FileDialog::builder()
                    .title(tr("Choose an output folder"))
                    .build();
                let folder = Media::directory(media, &window.settings.borrow());
                if folder.is_dir() {
                    dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
                }
                let weak = Rc::downgrade(&window);
                dialog.select_folder(Some(&owner), gio::Cancellable::NONE, move |result| {
                    if let (Some(window), Ok(file)) = (weak.upgrade(), result)
                        && let Some(path) = file.path()
                    {
                        window.set_folder(media, Some(path));
                    }
                });
            });
        }
    }
}

fn about_dialog() -> adw::AboutDialog {
    adw::AboutDialog::builder()
        .application_name("Scopefield")
        .application_icon(crate::APP_ID)
        .developer_name(format!("Mikhail Brylevskii · {}", tr("with Codex")))
        .version(crate::VERSION)
        .comments(tr("Built in collaboration with Codex"))
        .website(env!("CARGO_PKG_REPOSITORY"))
        .issue_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"))
        .copyright("© 2026 Mikhail Brylevskii")
        .license_type(gtk::License::MitX11)
        .build()
}

impl Window {
    fn set_folder(&self, media: Media, value: Option<std::path::PathBuf>) {
        self.mutate_settings(|settings| match media {
            Media::Photo => settings.photos = value,
            Media::Video => settings.videos = value,
        });
    }
}

fn folder_row(title: &str) -> (adw::ActionRow, gtk::Button, gtk::Button) {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle_lines(2)
        .build();
    let choose = text_button(tr("Choose"));
    let reset = gtk::Button::builder()
        .icon_name("edit-undo-symbolic")
        .tooltip_text(tr("Use default folder"))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    row.add_suffix(&choose);
    row.add_suffix(&reset);
    row.set_activatable_widget(Some(&choose));
    (row, choose, reset)
}

fn text_button(label: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(label)
        .valign(gtk::Align::Center)
        .build()
}

fn choice(title: &str, labels: &[&str], selected: Option<usize>) -> adw::ComboRow {
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(labels))
        .selected(selected.unwrap_or_default() as u32)
        .build()
}
