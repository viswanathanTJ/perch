// Runs inside run-headless.sh's private bus: starts the shell, then runs one test part.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import System from 'system';

import * as h from './harness.js';

const [root, out, mode, part, monitor] = ARGV;
h.env.root = root;
h.env.out = out;

const log = `${root}/shell.log`;
const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.STDERR_MERGE});
launcher.set_stdout_file_path(log);
const shell = launcher.spawnv(['gnome-shell', '--headless', '--no-x11', '--wayland-display', 'perch-test',
    '--virtual-monitor', monitor, `--mode=${mode}`]);

async function main() {
    const {default: run} = await import(`./parts/${part}.js`);
    if (!h.waitFor('the shell starts', () => h.busCall('NameHasOwner', 'org.gnome.Shell') && h.state(), 30000))
        return;
    const version = h.call('org.gnome.Shell', '/org/gnome/Shell', 'org.freedesktop.DBus.Properties', 'Get',
        '(ss)', ['org.gnome.Shell', 'ShellVersion'])[0];
    print(`GNOME Shell ${version}, ${mode} mode, ${monitor}`);
    h.sleep(1500);
    // The shell opens on the overview, which is modal.
    h.helper('HideOverview');
    if (!h.waitFor('the overview closes', () => !h.state().overview && h.state().modal === 0, 10000))
        return;
    // The extension's first call starts `perchd --mock`.
    h.env.enabledAt = GLib.get_monotonic_time();
    // The mock's CPU is 12%; a real daemon's is whatever it is.
    const numbers = () => (part === 'real' ? h.texts().some(t => /^[0-9]+%$/.test(t)) : h.texts().includes('12%'));
    h.expect('the extension is enabled and shows the daemon numbers',
        () => h.extensions('GetExtensionInfo', h.UUID)[0].state === 1 && numbers());
    h.sleep(300);
    run();
    const errors = h.extensions('GetExtensionErrors', h.UUID)[0];
    h.check('no extension errors at the end', errors.length === 0, errors);
}

const loop = new GLib.MainLoop(null, false);
GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
    main().catch(e => h.check('the driver finished', false, `${e.message}\n${e.stack}`)).finally(() => loop.quit());
    return GLib.SOURCE_REMOVE;
});
loop.run();
shell.send_signal(15);
shell.wait(null);

const lines = new TextDecoder().decode(GLib.file_get_contents(log)[1]).split('\n');
GLib.file_set_contents(`${out}/${part}-shell.log`, lines.join('\n'));
// A host with Perch installed says that it loads the copy under test instead, and Ubuntu's
// desktop icons run as a program of their own, which reports its own errors.
const bad = lines.filter(l => !/already installed in .* will not be loaded|^DING: /.test(l) &&
    /JS ERROR|JS WARNING|perch@perch\.org|Perch:|St-CRITICAL|Clutter-CRITICAL|already disposed/.test(l));
// Ours first, so another extension's noise cannot push them off the list.
bad.sort((a, b) => /perch@perch\.org|Perch:/.test(b) - /perch@perch\.org|Perch:/.test(a));
h.check('nothing from the extension in the shell log', bad.length === 0, bad.slice(0, 12));

print(h.env.failures ? `${h.env.failures} check(s) failed` : 'PASS');
System.exit(h.env.failures ? 1 : 0);
