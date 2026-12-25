use adw::prelude::*;

pub fn present(parent: &impl IsA<gtk::Widget>) {
    adw::AboutDialog::builder()
        .application_name("Perch")
        .application_icon(perch_proto::APP_ID)
        .developer_name("Perch contributors")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("A feather-light system monitor for GNOME")
        .license_type(gtk::License::Gpl30)
        .release_notes("<p>First release.</p>")
        .build()
        .present(Some(parent));
}
