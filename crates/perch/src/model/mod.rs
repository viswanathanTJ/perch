//! What the pages show, built from the daemon's lists. No GTK in here.
pub mod admin;
pub mod apps;
mod hardware;
pub mod layout;
pub mod live;
mod pages;
pub mod palette;
pub mod panels;
pub mod procs;
pub mod series;
pub mod words;

pub use hardware::*;
pub use pages::*;
