// Starting the daemon: the version the shell reports, a restart, and start_at_login = false.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as h from '../harness.js';

export default function run() {
    const {check, expect, waitFor, sleep, texts, popover, move, away, owned} = h;
    const info = h.extensions('GetExtensionInfo', h.UUID)[0];
    print(`note: GetExtensionInfo keys: ${Object.keys(info).sort().join(' ')}`);
    check('GetExtensionInfo reports the version on disk as "version-name"', info['version-name'] === '0.2.0', info);

    const pid = h.daemonPid();
    h.stopDaemon();
    expect('a killed daemon is started again', () => owned() && h.daemonPid() !== pid, 12000);
    expect('and its numbers come back', () => texts().includes('12%'));

    const configFile = `${h.env.root}/config/perch/config.toml`;
    h.disable();
    h.stopDaemon();
    waitFor('the daemon stops', () => !owned(), 3000);
    GLib.mkdir_with_parents(`${h.env.root}/config/perch`, 0o700);
    GLib.file_set_contents(configFile, 'start_at_login = false\n');
    h.enable();
    // Hovering asks for data and the window list goes out; neither may start it.
    h.hover('network', 'Waiting for Perch…');
    sleep(2500);
    move(...h.hotspot('cpu'));
    sleep(2500);
    check('with start_at_login off nothing starts the daemon',
        !owned() && texts().includes('—') && popover()?.texts.includes('Waiting for Perch…'),
        {owned: owned(), texts: texts(), popover: popover()?.texts});
    away();
    waitFor('it closes', () => !popover(), 2000);

    // What opening the window does.
    h.call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'StartServiceByName', '(su)', [h.NAME, 0]);
    expect('a daemon started by someone else is followed', () => texts().includes('12%'));
    h.stopDaemon();
    sleep(4000);
    check('and is not brought back when it quits', !owned() && texts().includes('—'), {owned: owned(), texts: texts()});

    h.disable();
    Gio.File.new_for_path(configFile).delete(null);
    h.enable();
    expect('with the default again the extension starts it', () => owned() && texts().includes('12%'));
}
