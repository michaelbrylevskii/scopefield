use super::*;
use crate::settings::Profile;

pub(super) struct Profiles {
    pub(super) dialog: adw::PreferencesDialog,
    pub(super) manage: gtk::Button,
    pub(super) quick_save: gtk::Button,
    picker: adw::ComboRow,
    status: adw::ActionRow,
    save: gtk::Button,
    save_action: gio::SimpleAction,
    revert: adw::ActionRow,
    copy: adw::ActionRow,
    rename: adw::ActionRow,
    delete: adw::ActionRow,
}

fn action(title: &'static str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(tr(title))
        .activatable(true)
        .build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    row
}

impl Profiles {
    pub(super) fn new() -> Self {
        let manage = gtk::Button::builder()
            .icon_name("view-list-symbolic")
            .tooltip_text(tr("Manage profiles"))
            .css_classes(["capture-header-control"])
            .build();
        let quick_save = gtk::Button::builder()
            .icon_name("document-save-symbolic")
            .tooltip_text(tr("Save profile (Ctrl+Shift+S)"))
            .css_classes(["capture-header-control", "profile-save"])
            .build();
        let dialog = adw::PreferencesDialog::builder()
            .title(tr("Profiles"))
            .search_enabled(false)
            .content_width(440)
            .build();
        let page = adw::PreferencesPage::new();
        let current = adw::PreferencesGroup::new();
        let picker = adw::ComboRow::builder()
            .use_markup(false)
            .title(tr("Current profile"))
            .build();
        current.add(&picker);
        let status = adw::ActionRow::builder().subtitle_lines(2).build();
        let save = gtk::Button::builder()
            .label(tr("Save"))
            .css_classes(["suggested-action"])
            .valign(gtk::Align::Center)
            .build();
        status.add_suffix(&save);
        status.set_activatable_widget(Some(&save));
        current.add(&status);
        page.add(&current);

        let actions = adw::PreferencesGroup::new();
        let copy = action("Save as…", "document-save-as-symbolic");
        let rename = action("Rename…", "document-edit-symbolic");
        let revert = action("Discard changes", "document-revert-symbolic");
        let delete = action("Delete profile…", "user-trash-symbolic");
        delete.add_css_class("error");
        for row in [&copy, &rename, &revert, &delete] {
            actions.add(row);
        }
        page.add(&actions);
        dialog.add(&page);
        Self {
            dialog,
            manage,
            quick_save,
            picker,
            status,
            save,
            revert,
            copy,
            rename,
            delete,
            save_action: gio::SimpleAction::new("save-profile", None),
        }
    }

    fn sync(&self, settings: &Settings, locked: bool) {
        let dirty = settings.modified();
        self.save_action.set_enabled(dirty);
        self.status.set_title(tr(if dirty {
            "Unsaved changes"
        } else {
            "No unsaved changes"
        }));
        self.status.set_subtitle(&glib::markup_escape_text(
            &settings
                .profile()
                .camera_title()
                .unwrap_or_else(|| tr("No camera selected").to_string()),
        ));
        self.picker.set_sensitive(!locked);
        self.copy.set_sensitive(!locked);
        self.rename.set_sensitive(!locked);
        self.revert.set_sensitive(!locked && dirty);
        self.delete
            .set_sensitive(!locked && settings.profiles.len() > 1);
    }

    pub(super) fn connect(&self, window: &Rc<Window>, app: &adw::Application) {
        let owner = window.owner.upgrade().unwrap();
        let dialog = self.dialog.downgrade();
        self.manage.connect_clicked(move |button| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.present(Some(button));
            }
        });
        let weak = Rc::downgrade(window);
        let save = &self.save_action;
        save.connect_activate(move |_, _| {
            if let Some(window) = weak.upgrade() {
                window.save_profile();
            }
        });
        owner.add_action(save);
        app.set_accels_for_action("win.save-profile", &["<Control><Shift>s"]);
        self.quick_save.set_action_name(Some("win.save-profile"));
        self.save.set_action_name(Some("win.save-profile"));

        let weak = Rc::downgrade(window);
        self.picker.connect_selected_notify(move |row| {
            if let Some(window) = weak.upgrade().filter(|window| !window.updating.get()) {
                window.profile_switch(row.selected() as usize);
            }
        });
        for (row, operation) in [
            (&self.copy, Operation::Copy),
            (&self.rename, Operation::Rename),
            (&self.revert, Operation::Revert),
            (&self.delete, Operation::Delete),
        ] {
            let weak = Rc::downgrade(window);
            row.connect_activated(move |_| {
                if let Some(window) = weak.upgrade() {
                    window.confirm_edit(operation);
                }
            });
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Rename,
    Copy,
    Delete,
    Revert,
}

impl Window {
    pub(super) fn edit_profile(&self, mutate: impl FnOnce(&mut Profile)) {
        mutate(self.settings.borrow_mut().profile_mut());
        self.sync_profile_state();
    }

    pub(super) fn sync_profile_state(&self) {
        let settings = self.settings.borrow();
        self.profile_panel.sync(&settings, self.camera_locked());
        self.profiles.set_tooltip_text(Some(&format!(
            "{}{}",
            settings.profile().name,
            if settings.modified() { " •" } else { "" }
        )));
    }

    pub(super) fn sync_profile_picker(&self) {
        let settings = self.settings.borrow();
        let labels = settings
            .profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>();
        let replace_model =
            self.profiles
                .model()
                .and_downcast::<gtk::StringList>()
                .is_none_or(|model| {
                    model.n_items() as usize != labels.len()
                        || labels.iter().enumerate().any(|(index, label)| {
                            model.string(index as u32).as_deref() != Some(*label)
                        })
                });
        let updating = self.updating.replace(true);
        if replace_model {
            let model = gtk::StringList::new(&labels);
            self.profiles.set_model(Some(&model));
            self.profile_panel.picker.set_model(Some(&model));
        }
        self.profiles.set_selected(settings.active as u32);
        self.profile_panel
            .picker
            .set_selected(settings.active as u32);
        self.updating.set(updating);
        self.sync_profile_state();
    }

    fn persist_profiles(&self, next: Settings) -> bool {
        if !self.write_settings(&next) {
            return false;
        }
        self.settings.replace(next);
        self.sync_profile_picker();
        self.preferences.sync(&self.settings.borrow());
        true
    }

    fn save_profile(&self) -> bool {
        if !self.settings.borrow().modified() {
            return true;
        }
        let mut next = self.settings.borrow().clone();
        next.commit_profile();
        if !self.persist_profiles(next) {
            return false;
        }
        self.toast(tr("Profile saved"));
        true
    }

    pub(super) fn profile_switch(self: &Rc<Self>, index: usize) {
        let settings = self.settings.borrow();
        let active = settings.active;
        if active == index {
            return;
        }
        let valid = index < settings.profiles.len() && !self.camera_locked();
        drop(settings);
        // A dropdown changes its selection before notifying us. Keep the old profile
        // visible until the user resolves the draft and the settings file is written.
        self.updating.set(true);
        self.profiles.set_selected(active as u32);
        self.profile_panel.picker.set_selected(active as u32);
        self.updating.set(false);
        if valid {
            self.resolve_edits(Some(index));
        }
    }

    pub(super) fn resolve_edits(self: &Rc<Self>, target: Option<usize>) {
        let switch = move |window: &Rc<Self>, save: bool| {
            if let Some(index) = target {
                let mut next = window.settings.borrow().clone();
                if save {
                    next.commit_profile();
                }
                next.select_profile(index);
                if window.persist_profiles(next) {
                    window.apply_profile();
                }
            } else if let Some(owner) = window.owner.upgrade() {
                if save && !window.save_profile() {
                    return;
                }
                window.settings.borrow_mut().draft = None;
                owner.close();
            }
        };
        if !self.settings.borrow().modified() {
            switch(self, false);
            return;
        }
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        if owner
            .visible_dialog()
            .is_some_and(|dialog| dialog.is::<adw::AlertDialog>())
        {
            return;
        }
        let name = self.settings.borrow().profile().name.clone();
        let dialog = adw::AlertDialog::builder()
            .heading(tr("Save profile changes?"))
            .body(format!(
                "{}\n{}",
                name,
                tr("Discarding will lose your changes to this profile.")
            ))
            .body_use_markup(false)
            .close_response("cancel")
            .default_response("save")
            .build();
        dialog.add_response("cancel", tr("Cancel"));
        dialog.add_response("discard", tr("Discard"));
        dialog.add_response("save", tr("Save"));
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if let Some(window) = weak.upgrade()
                && matches!(response, "discard" | "save")
            {
                switch(&window, response == "save");
            }
        });
        dialog.present(Some(&owner));
    }

    fn confirm_edit(self: &Rc<Self>, operation: Operation) {
        if self.camera_locked() {
            return;
        }
        let (title, accept) = match operation {
            Operation::Rename => ("Rename profile", "Rename"),
            Operation::Copy => ("Save as a new profile", "Save"),
            Operation::Delete => ("Delete profile?", "Delete"),
            Operation::Revert => ("Discard changes?", "Discard"),
        };
        let name = self.settings.borrow().profile().name.clone();
        let dialog = adw::AlertDialog::builder()
            .heading(tr(title))
            .body_use_markup(false)
            .close_response("cancel")
            .build();
        dialog.add_response("cancel", tr("Cancel"));
        dialog.add_response("apply", tr(accept));
        let entry = adw::EntryRow::builder().title(tr("Profile name")).build();
        if matches!(operation, Operation::Delete | Operation::Revert) {
            let detail = if operation == Operation::Delete {
                tr("The profile and its changes will be removed. Your captures will be kept.")
            } else {
                tr("The saved camera settings will be reapplied.")
            };
            dialog.set_body(&format!("{name}\n{detail}"));
            dialog.set_response_appearance("apply", adw::ResponseAppearance::Destructive);
        } else {
            let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
            list.append(&entry);
            dialog.set_extra_child(Some(&list));
            dialog.set_default_response(Some("apply"));
            dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);

            entry.set_activates_default(true);
            let weak = Rc::downgrade(self);
            let prompt = dialog.downgrade();
            entry.connect_changed(move |field| {
                if let (Some(window), Some(prompt)) = (weak.upgrade(), prompt.upgrade()) {
                    let text = field.text();
                    let trimmed = text.trim();
                    let candidate = trimmed.to_lowercase();
                    let too_long = trimmed.chars().count() > 50;
                    let settings = window.settings.borrow();
                    let duplicate = settings
                        .profiles
                        .iter()
                        .any(|p| p.name.to_lowercase() == candidate);
                    prompt.set_response_enabled(
                        "apply",
                        !duplicate && !candidate.is_empty() && !too_long,
                    );
                    prompt.set_body(if too_long {
                        tr("Use up to 50 characters")
                    } else if duplicate {
                        tr("A profile already uses this name")
                    } else {
                        ""
                    });
                }
            });
            dialog.set_response_enabled("apply", false);
            if operation == Operation::Rename {
                entry.set_text(&name);
                entry.select_region(0, -1);
            }
        }
        let field = entry.clone();
        let weak = Rc::downgrade(self);
        dialog.connect_response(Some("apply"), move |_, _| {
            if let Some(window) = weak.upgrade().filter(|window| !window.camera_locked()) {
                window.manage_profile(operation, field.text().trim().into());
            }
        });
        dialog.present(Some(&self.profile_panel.dialog));
        if matches!(operation, Operation::Rename | Operation::Copy) {
            entry.grab_focus();
        }
    }

    fn manage_profile(self: &Rc<Self>, operation: Operation, name: String) {
        let mut next = self.settings.borrow().clone();
        let index = next.active;
        match operation {
            Operation::Rename => {
                next.profiles[index].name.clone_from(&name);
                if let Some(profile) = next.draft.as_mut() {
                    profile.name = name;
                }
            }
            Operation::Copy => {
                let mut profile = next.profile().clone();
                profile.name = name;
                next.profiles.push(profile);
                next.select_profile(next.profiles.len() - 1);
            }
            Operation::Delete if next.profiles.len() > 1 => {
                next.profiles.remove(index);
                next.select_profile(index.min(next.profiles.len() - 1));
            }
            Operation::Delete => return,
            Operation::Revert => {
                self.settings.borrow_mut().draft = None;
                self.sync_profile_state();
                self.apply_profile();
                return;
            }
        }
        if self.persist_profiles(next) && operation == Operation::Delete {
            self.apply_profile();
        }
    }
}

#[cfg(test)]
impl Window {
    pub(super) fn exercise_profile_actions(self: &Rc<Self>) {
        let original = self.settings.borrow().profile().clone();
        let count = self.settings.borrow().profiles.len();
        self.edit_profile(|profile| {
            profile.controls.insert(101, 42);
        });
        self.manage_profile(Operation::Rename, "Renamed".into());
        let saved = Settings::load(&self.settings_path).unwrap();
        assert_eq!(saved.profile().name, "Renamed");
        assert_eq!(saved.profile().controls, original.controls);
        assert!(self.settings.borrow().modified());
        self.manage_profile(Operation::Copy, "New profile".into());
        let saved = Settings::load(&self.settings_path).unwrap();
        assert_eq!(saved.profiles.len(), count + 1);
        assert_eq!(saved.profile().controls.get(&101), Some(&42));
        assert!(!self.settings.borrow().modified());
        self.edit_profile(|profile| profile.controls.clear());
        assert!(self.profile_panel.save.is_sensitive());
        self.profile_panel.save.emit_clicked();
        assert!(
            Settings::load(&self.settings_path)
                .unwrap()
                .profile()
                .controls
                .is_empty()
        );
        self.edit_profile(|profile| {
            profile.controls.insert(101, 75);
        });
        self.manage_profile(Operation::Revert, String::new());
        assert!(self.settings.borrow().profile().controls.is_empty());
        self.manage_profile(Operation::Delete, String::new());
        assert_eq!(self.settings.borrow().profiles.len(), count);
        assert!(!self.settings.borrow().modified());
    }
}
