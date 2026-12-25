// What the headless test parts share: the shell of this sandbox, the helper extension inside it,
// the daemon on its bus, and a stand-in daemon for what `perchd --mock` cannot do.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

export const UUID = 'perch@perch.org';
export const NAME = 'org.perch.Monitor1';
const PATH = '/org/perch/Monitor1';
export const bus = Gio.DBus.session;
export const here = GLib.path_get_dirname(GLib.filename_from_uri(import.meta.url)[0]);
export const env = {root: '', out: '', enabledAt: 0, failures: 0};

export const check = (name, ok, detail) => {
    print(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok || detail === undefined ? '' : ` -- ${JSON.stringify(detail)}`}`);
    if (!ok)
        env.failures++;
};

// Running a main loop (not usleep) lets the fake daemon answer while the test waits.
export function sleep(ms) {
    const loop = new GLib.MainLoop(null, false);
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => (loop.quit(), GLib.SOURCE_REMOVE));
    loop.run();
}

export function call(dest, path, iface, method, signature = null, args = []) {
    const parameters = signature ? new GLib.Variant(signature, args) : null;
    return bus.call_sync(dest, path, iface, method, parameters, null, Gio.DBusCallFlags.NONE, 10000, null)
        .recursiveUnpack();
}

export const helper = (method, signature, ...args) =>
    call('org.gnome.Shell', '/org/perch/Test', 'org.perch.Test', method, signature, args);
export const extensions = (method, ...args) =>
    call('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell.Extensions', method, args.length ? '(s)' : null, args);
export const daemon = (method, signature, ...args) => call(NAME, PATH, NAME, method, signature, args);
export const busCall = (method, name) =>
    call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', method, '(s)', [name])[0];
export const owned = () => busCall('NameHasOwner', NAME);
export const daemonPid = () => busCall('GetConnectionUnixProcessID', NAME);
export const stopDaemon = () => GLib.spawn_command_line_sync(`kill ${daemonPid()}`);

// The sandbox's keyfile settings sometimes drop the second of the two writes the shell makes to
// enable an extension. Only that case is retried: a failing enable() still counts as a failure.
export function enable() {
    env.enabledAt = GLib.get_monotonic_time();
    extensions('EnableExtension', UUID);
    sleep(500);
    if (!extensions('GetExtensionInfo', UUID)[0].enabled) {
        print('note: the settings write was lost, enabling again');
        extensions('EnableExtension', UUID);
    }
    // Ubuntu's session restarts its own extensions with ours, which takes longer.
    waitFor('the button is back', () => state().indicator?.hotspots.length, 5000);
}

export function disable() {
    extensions('DisableExtension', UUID);
    sleep(400);
}

export const state = () => JSON.parse(helper('State')[0]);
export const texts = () => state().indicator?.texts ?? [];
export const popover = () => state().popovers[0];
export const move = (x, y) => helper('Move', '(dd)', x, y);
export const away = () => move(200, 700);
export const click = () => helper('Click');

export function waitFor(what, condition, timeout = 8000) {
    const end = GLib.get_monotonic_time() + timeout * 1000;
    let last;
    while (GLib.get_monotonic_time() < end) {
        try {
            if ((last = condition()))
                return true;
        } catch (e) {
            last = e.message;
        }
        sleep(100);
    }
    let seen;
    try {
        seen = {bar: state().indicator?.texts, popover: popover()?.texts};
    } catch {
        // The shell itself may be what never came up.
    }
    check(what, false, {timedOutAfterMs: timeout, last, ...seen});
    return false;
}

export const expect = (what, condition, timeout) => waitFor(what, condition, timeout) && check(what, true);

// X keysyms; Clutter's names for them are not loadable outside the shell.
const KEYS = {
    space: 0x20, Tab: 0xff09, Return: 0xff0d, Escape: 0xff1b, Left: 0xff51, Up: 0xff52, Right: 0xff53,
    Down: 0xff54, Control_L: 0xffe3, Alt_L: 0xffe9,
};

export const key = (name, down) => helper('Key', '(ub)', KEYS[name], down);

export function pressKey(name, held = 0) {
    key(name, true);
    sleep(held);
    key(name, false);
    sleep(60);
}

export const centre = r => [r.x + r.w / 2, r.y + r.h / 2];
export const hotspot = panel => centre(state().indicator.hotspots.find(h => h.panel === panel));

/** Moves the pointer onto a pill and waits for its panel to have content. */
export function hover(panel, expected) {
    away();
    sleep(450);
    move(...hotspot(panel));
    waitFor(`the ${panel} panel opens`, () => popover()?.texts.includes(expected), 4000);
    sleep(150);
}

export function leave() {
    away();
    waitFor('the panel closes', () => !popover(), 2000);
}

export function setConfig(change) {
    const config = JSON.parse(daemon('GetConfig')[0]);
    change(config);
    daemon('SetConfig', '(s)', JSON.stringify(config));
    sleep(350);
}

/** The part of the top bar Perch's rightmost button is in, a little wider. */
export function barShot(name) {
    const {indicator} = state();
    const x = Math.max(0, Math.floor(indicator.x) - 8);
    const width = Math.min(1440 - x, Math.ceil(indicator.w) + 24);
    helper('Screenshot', '(siiii)', `${env.out}/${name}.png`, x, 0, width, Math.ceil(indicator.h));
}

export const areaShot = (name, x, y, w, h) =>
    helper('Screenshot', '(siiii)', `${env.out}/${name}.png`, Math.floor(x), Math.floor(y), Math.ceil(w), Math.ceil(h));

/** The open panel with its pill above it. */
export function popoverShot(name) {
    const p = popover();
    areaShot(name, p.x, 0, p.w, p.y + p.h + 8);
}

export const launches = () => {
    try {
        return new TextDecoder().decode(GLib.file_get_contents(`${env.root}/launched`)[1]).trim().split('\n');
    } catch {
        return [];
    }
};

const INTERFACE_XML = `<node><interface name="${NAME}">
    <method name="GetConfig"><arg type="s" direction="out"/></method>
    <method name="GetTotals"><arg type="s" direction="out"/></method>
    <method name="GetHardware"><arg type="s" direction="out"/></method>
    <method name="GetHistory"><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
    <method name="GetTopApps"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="out"/></method>
    <method name="Stop"><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
    <method name="SetWindows"><arg type="au" direction="in"/></method>
    <signal name="Totals"><arg type="s"/></signal>
    <signal name="ConfigChanged"><arg type="s"/></signal>
</interface></node>`;

/**
 * Takes the daemon's place in this process, starting from the mock's data. The returned object
 * holds that data for the test to change, and records every call.
 */
export function fakeDaemon() {
    const fake = {
        calls: [],
        windows: [],
        windowTimes: [],
        stops: [],
        silent: false,
        // Method calls to answer with an error, as `GetTopApps disk` or `GetHardware`.
        failing: new Set(),
        // Methods that are never answered.
        stalled: new Set(),
        config: JSON.parse(daemon('GetConfig')[0]),
        totals: JSON.parse(daemon('GetTotals')[0]),
        top: JSON.parse(daemon('GetTopApps', '(su)', 'memory', 20)[0]).apps,
        hardware: JSON.parse(daemon('GetHardware')[0]),
        history: JSON.parse(daemon('GetHistory', '(s)', 'five-minutes')[0]),
        // Returns the text of a Stop answer, or throws.
        onStop: ids => JSON.stringify(ids.map(id => ({id, outcome: 'signalled'}))),
    };
    const reply = text => new GLib.Variant('(s)', [text]);
    const answers = {
        GetConfig: () => JSON.stringify(fake.config),
        GetTotals: () => JSON.stringify(fake.totals),
        GetHardware: () => JSON.stringify(fake.hardware),
        GetHistory: () => JSON.stringify(fake.history),
        // As TopApps::of: largest first, and none that uses none of it.
        GetTopApps: (by, rows) => {
            const amount = by === 'network' ? a => a.down + a.up : a => a[by];
            const sorted = fake.top.filter(a => amount(a) > 0).sort((a, b) => amount(b) - amount(a));
            return JSON.stringify({apps: sorted.slice(0, rows)});
        },
        Stop: text => {
            const ids = JSON.parse(text);
            fake.stops.push(ids);
            return fake.onStop(ids);
        },
    };
    const node = Gio.DBusNodeInfo.new_for_xml(INTERFACE_XML);
    fake.registration = bus.register_object(PATH, node.interfaces[0], (connection, sender, path, iface, method, parameters, invocation) => {
        const args = parameters.recursiveUnpack();
        fake.calls.push([method, ...args].join(' '));
        if (fake.silent || fake.stalled.has(method))
            return;
        if (method === 'SetWindows') {
            fake.windows.push(args[0]);
            fake.windowTimes.push(GLib.get_monotonic_time());
            invocation.return_value(null);
            return;
        }
        try {
            if (fake.failing.has(method) || fake.failing.has(`${method} ${args[0]}`))
                throw new Error('asked to fail');
            invocation.return_value(reply(answers[method](...args)));
        } catch (e) {
            invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', e.message);
        }
    }, null, null);
    fake.asked = method => fake.calls.filter(c => c.startsWith(method));
    fake.emit = (totals = fake.totals) => {
        fake.totals = totals;
        bus.emit_signal(null, PATH, NAME, 'Totals', reply(JSON.stringify(totals)));
        sleep(250);
    };
    fake.setConfig = change => {
        change(fake.config);
        bus.emit_signal(null, PATH, NAME, 'ConfigChanged', reply(JSON.stringify(fake.config)));
        sleep(350);
    };
    let ticker = 0;
    fake.own = () => {
        fake.owner = Gio.bus_own_name_on_connection(bus, NAME, Gio.BusNameOwnerFlags.NONE, null, null);
        // Signals every second, as the real daemon does, or the extension takes it for dead.
        ticker = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 1000, () => {
            if (!fake.silent)
                bus.emit_signal(null, PATH, NAME, 'Totals', reply(JSON.stringify(fake.totals)));
            return GLib.SOURCE_CONTINUE;
        });
    };
    fake.disown = () => {
        GLib.source_remove(ticker);
        Gio.bus_unown_name(fake.owner);
    };
    return fake;
}

/** Replaces the mock daemon with a fake one that the extension picks up. */
export function takeOver() {
    const fake = fakeDaemon();
    fake.config.refresh_secs = 1;
    GLib.unlink(`${env.root}/data/dbus-1/services/${NAME}.service`);
    sleep(300);
    stopDaemon();
    waitFor('the mock daemon stops', () => !owned(), 3000);
    fake.own();
    waitFor('the fake daemon is picked up', () => fake.asked('GetTotals').length > 0 && texts().includes('12%'));
    return fake;
}
