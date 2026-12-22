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

fn main() -> glib::ExitCode {
    if let Err(error) = gst::init() {
        eprintln!("Could not initialize GStreamer: {error}");
        return glib::ExitCode::FAILURE;
    }
    let app = adw::Application::builder()
        .application_id("io.github.michaelbrylevskii.Scopefield")
        .build();
    app.add_main_option(
        "test-source",
        glib::Char::from(b't'),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Use an artificial camera for testing",
        None,
    );
    app.connect_handle_local_options(|app, options| {
        if options.contains("test-source") {
            app.set_flags(gio::ApplicationFlags::NON_UNIQUE);
            app.add_action(&gio::SimpleAction::new("test-source", None));
        }
        std::ops::ControlFlow::Continue(())
    });
    app.connect_startup(|_| window::install_style());
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
        } else {
            window::show(app, app.has_action("test-source"));
        }
    });
    app.run()
}
