// A plain window, so the test can see the extension report its owner.
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';

Gtk.init();
new Gtk.Window({title: 'Perch test window', default_width: 300, default_height: 200}).present();
new GLib.MainLoop(null, false).run();
