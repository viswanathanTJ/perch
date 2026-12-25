mod cli;
mod daemon;
mod format;
mod model;
mod settings;
mod stop;
mod topbar;
mod ui;

use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::rc::Rc;

/// Without a graphics chip GTK has the processor imitate one, which takes four times the
/// work and 100 MB more than drawing directly. Either variable, set by the user, wins.
fn draw_directly_without_graphics() {
    let chip = std::fs::read_dir("/dev/dri").is_ok_and(|mut devices| {
        devices.any(|d| d.is_ok_and(|d| d.file_name().to_string_lossy().starts_with("renderD")))
    });
    let chosen = ["GSK_RENDERER", "GDK_DISABLE"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    if !chip && !chosen {
        std::env::set_var("GSK_RENDERER", "cairo");
        std::env::set_var("GDK_DISABLE", "gl,vulkan");
    }
}

/// GTK asks the desktop portal for the theme and waits 25 s per question. Right after login
/// the portal may not answer yet, which kept the window from opening for over a minute.
/// A program outside a sandbox can read the same settings directly.
fn skip_the_portal() {
    let debug = std::env::var("GDK_DEBUG").unwrap_or_default();
    let flags = [debug.as_str(), "no-portals"];
    let flags: Vec<_> = flags.into_iter().filter(|f| !f.is_empty()).collect();
    std::env::set_var("GDK_DEBUG", flags.join(","));
    std::env::set_var("ADW_DISABLE_PORTAL", "1");
}

fn main() -> glib::ExitCode {
    // Before anything starts a thread or initialises GTK.
    draw_directly_without_graphics();
    skip_the_portal();
    gio::resources_register_include!("perch.gresource").expect("built by build.rs");
    // Checked here so a typo is reported in the terminal it was typed in.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(message) = cli::parse(&args) {
        eprintln!("perch: {message}\n{}", cli::USAGE);
        return glib::ExitCode::from(2);
    }
    let app = adw::Application::builder()
        .application_id(perch_proto::APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    let window: Rc<RefCell<Option<Rc<ui::Window>>>> = Rc::default();

    // A second `perch --tab idle` lands here too, and steers the window already open.
    app.connect_command_line(move |app, command_line| {
        let args = command_line.arguments();
        let args: Vec<_> = args.iter().skip(1).map(|a| a.to_string_lossy()).collect();
        let options = cli::parse(&args).unwrap_or_default();
        let window = window
            .borrow_mut()
            .get_or_insert_with(|| ui::Window::new(app))
            .clone();
        window.open(&options);
        glib::ExitCode::SUCCESS
    });

    app.connect_startup(|app| {
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate({
            let app = app.downgrade();
            move |_, _| {
                if let Some(app) = app.upgrade() {
                    app.quit();
                }
            }
        });
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.set_accels_for_action("win.search", &["<Control>k"]);
        app.set_accels_for_action("win.filter", &["<Control>f"]);
        app.set_accels_for_action("win.preferences", &["<Control>comma"]);
        app.set_accels_for_action("win.show-help-overlay", &["<Control>question"]);
        app.set_accels_for_action("win.next-page", &["<Control>Tab"]);
        app.set_accels_for_action(
            "win.previous-page",
            &["<Control><Shift>Tab", "<Control><Shift>ISO_Left_Tab"],
        );
        app.set_accels_for_action("win.sidebar", &["F9"]);
        app.set_accels_for_action("win.refresh", &["F5"]);
        let keys = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "minus", "equal",
        ];
        for (page, key) in model::Page::ALL.into_iter().zip(keys) {
            let action = format!("win.page::{}", page.name());
            app.set_accels_for_action(
                &action,
                &[&format!("<Control>{key}"), &format!("<Alt>{key}")],
            );
        }
    });

    app.run()
}
