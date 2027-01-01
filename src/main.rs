mod camera;
mod capture;
mod controls;
mod i18n;
mod output;
mod recording;
mod settings;
mod shutter;
mod window;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "io.github.michaelbrylevskii.Scopefield";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn install_resources() {
    gio::resources_register_include!("scopefield.gresource")
        .expect("Could not register Scopefield's icon");
    let display = gtk::gdk::Display::default().expect("GTK requires a display");
    gtk::IconTheme::for_display(&display)
        .add_resource_path("/io/github/michaelbrylevskii/Scopefield/icons");
    gtk::Window::set_default_icon_name(APP_ID);
}

fn main() -> glib::ExitCode {
    if let Err(error) = gst::init() {
        eprintln!("Could not initialize GStreamer: {error}");
        return glib::ExitCode::FAILURE;
    }
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.add_main_option(
        "version",
        glib::Char::from(b'V'),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Print the application version",
        None,
    );
    app.add_main_option(
        "test-source",
        glib::Char::from(b't'),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Use an artificial camera for testing",
        None,
    );
    app.connect_handle_local_options(|app, options| {
        if options.contains("version") {
            println!("Scopefield {VERSION}");
            return std::ops::ControlFlow::Break(glib::ExitCode::SUCCESS);
        }
        if options.contains("test-source") {
            app.set_flags(gio::ApplicationFlags::NON_UNIQUE);
            app.add_action(&gio::SimpleAction::new("test-source", None));
        }
        std::ops::ControlFlow::Continue(())
    });
    app.connect_startup(|_| {
        install_resources();
        window::install_style();
    });
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
        } else {
            window::show(app, app.has_action("test-source"));
        }
    });
    app.run()
}
