// The extension against the real perchd: every item and panel, Stop, moving items, the cup.
// Run by real-daemon.sh, not run-headless.sh. It prints no names and takes no pictures.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as h from '../harness.js';

const read = path => {
    try {
        return new TextDecoder().decode(GLib.file_get_contents(path)[1]);
    } catch {
        return '';
    }
};

// This run's own processes, by the runtime directory they carry.
function ours(match) {
    const found = [];
    const proc = Gio.File.new_for_path('/proc').enumerate_children('standard::name', 0, null);
    for (let info; (info = proc.next_file(null));) {
        const pid = info.get_name();
        if (/^\d+$/.test(pid) && read(`/proc/${pid}/environ`).split('\0').includes(`XDG_RUNTIME_DIR=${h.env.root}/run`) &&
            match(read(`/proc/${pid}/cmdline`).split('\0')))
            found.push(pid);
    }
    return found;
}

const daemons = () => ours(c => c[0].endsWith('/perchd'));
const burner = k => ours(c => c[0].includes('python') && c.some(a => a.endsWith(`perch_burner_${k}.py`)));
const json = method => JSON.parse(h.daemon(method)[0]);

const KINDS = ['cpu', 'ram', 'swap', 'disk', 'ring', 'network', 'temperature', 'battery'];

export default function run() {
    const {check, sleep, state, texts, popover, move, away} = h;
    const contained = GLib.file_test('/run/.containerenv', GLib.FileTest.EXISTS);
    const [perchd] = daemons();
    const mine = GLib.file_read_link('/proc/self/ns/pid');
    check('perchd is the real one, and it and the burners are this run\'s',
        perchd && !read(`/proc/${perchd}/cmdline`).includes('--mock') && burner('a').length === 1 && burner('b').length === 1);
    // Nothing below may run against a daemon that sees the machine's processes.
    const isolated = contained || GLib.file_read_link(`/proc/${perchd}/ns/pid`) !== mine;
    check('perchd has a PID namespace of its own', isolated);
    if (!isolated)
        return;
    const apps = json('GetApps').apps;
    check(`it sees ${apps.length} apps`, apps.length > 0);

    // Every bar item.
    h.setConfig(c => {
        c.refresh_secs = 1;
        c.bar.swap_above = 0;
        c.bar.items.forEach(i => (i.shown = KINDS.includes(i.kind)));
    });
    sleep(6000);
    const totals = json('GetTotals');
    const bar = texts();
    print(`note: swap ${!!totals.swap_total}, temperature ${totals.temp_c != null}, battery ${!!totals.battery}`);
    for (const word of ['CPU', 'RAM', 'DISK', ...totals.swap_total ? ['SWAP'] : []])
        check(`the bar has ${word}`, bar.includes(word), bar);
    check('two rates', bar.filter(t => /^[\d.]+ [KMG]B\/s$/.test(t)).length === 2, bar);
    check('a temperature when the machine reports one', bar.some(t => t.endsWith('°C')) === (totals.temp_c != null), bar);
    const battery = bar.filter(t => t.endsWith('%')).length - (totals.swap_total ? 4 : 3);
    check('a battery level when it has one', battery === (totals.battery ? 1 : 0), bar);
    check('no dashes', !bar.includes('—'), bar);

    // Every hover panel, its graph and its list.
    const panels = state().indicator.hotspots.map(s => s.panel);
    print(`note: panels ${panels.join(' ')}`);
    check('a panel for each thing', ['cpu', 'memory', 'disk', 'network'].every(p => panels.includes(p)), panels);
    for (const panel of panels) {
        const detail = panel === 'temperature' || panel === 'battery';
        away();
        sleep(450);
        move(...h.hotspot(panel));
        h.waitFor(`${panel}: opens with content`, () => popover() && (detail ? popover().facts.length
            : popover().rows.length || popover().texts.includes('No apps are using the internet')), 9000);
        sleep(1500);
        const p = popover();
        const points = p.graph?.points ?? [];
        check(`${panel}: graph has history`, points.length && points.every(n => n > 1), p.graph);
        check(`${panel}: ${detail ? `${p.facts.length} facts` : `${p.rows.length} rows`}, no dash for a value`,
            !detail ? p.rows.every(r => r.value !== '—') : p.facts.every(f => f[1] !== '—'), detail ? p.facts.map(f => f[0]) : p.rows.length);
        if (panel === 'battery') {
            const power = p.facts.find(f => f[0] === 'Power');
            const end = popover().graph.last[0];
            check('the Power line is what the graph ends on', power ? power[1] === `${end.toFixed(1)} W` : end == null, {power, end});
        }
    }
    h.leave();

    stop();
    moves();
    cup(perchd);
}

// Stop on a process this test started, and on no other row.
function stop() {
    const {check, expect, sleep, popover, move} = h;
    h.hover('cpu', 'CPU');
    const row = () => popover().rows.find(r => r.name?.includes('perch_burner_a'));
    if (!h.waitFor('the burner is listed with a Stop button', () => row()?.button, 6000))
        return;
    const listed = json('GetApps').apps.filter(a => a.name === row().name);
    const own = listed.length === 1 && listed[0].processes.length === 1 && listed[0].processes[0].command.includes('perch_burner_a.py');
    check('that row is the burner and nothing else', own, listed.length);
    if (!own)
        return;
    const press = label => {
        const found = row();
        if (found?.button?.label !== label)
            return check(`the burner's row still says ${label}`, false, found);
        move(...h.centre(found.button));
        sleep(120);
        h.click();
        return true;
    };
    if (!press('Stop'))
        return;
    expect('the first click asks', () => row().button.label === 'Sure?', 2000);
    sleep(600);
    if (!press('Sure?'))
        return;
    expect('the burner is gone', () => burner('a').length === 0, 8000);
    check('and the other one and perchd are not', burner('b').length === 1 && daemons().length === 1);
    const log = read(`${h.env.root}/state/perch/actions.log`).trim().split('\n');
    check('perchd logged the one stop', log.length === 1 && log[0].includes('perch_burner_a'), log.length);
    // The list holds still under the pointer, so the row stays and says what happened.
    expect('and its row says so', () => row()?.button.label === 'Stopped', 8000);
    h.leave();
}

// A change of configuration moves items about.
function moves() {
    const {check, expect, sleep, state, popover} = h;
    const place = places => h.setConfig(c => c.bar.items.forEach(i => (i.position = places[i.kind] ?? 'right')));
    const has = (position, text) => state().buttons[position]?.texts.some(t => text instanceof RegExp ? text.test(t) : t === text);
    place({cpu: 'left', battery: 'left', network: 'center', ring: 'center', temperature: 'center'});
    sleep(1500);
    check('CPU and battery on the left, rates and temperature in the centre, the rest on the right',
        has('left', 'CPU') && has('center', /B\/s$/) && has('right', 'RAM') && !has('right', 'CPU') &&
        state().buttons.left.box === 'left' && state().buttons.center.box === 'center', state().buttons);
    h.hover('cpu', 'CPU');
    expect('a panel opens under an item on the left', () => popover().rows.length && popover().graph.points[0] > 1, 6000);
    h.leave();
    place(Object.fromEntries(KINDS.map(k => [k, 'center'])));
    sleep(1200);
    check('everything in the centre is one button', Object.keys(state().buttons).join() === 'center', state().buttons);
    h.setConfig(c => (c.network.unit = 'bits'));
    expect('bits instead of bytes', () => has('center', /b\/s$/), 4000);
    place({});
    sleep(1200);
    check('and back on the right', Object.keys(state().buttons).join() === 'right', state().buttons);
}

// Keep awake, with a stand-in logind on the sandbox's own system bus.
function cup(perchd) {
    const {check, expect, sleep, state} = h;
    const address = `unix:path=${h.env.root}/run/system`;
    const private_ = read(`/proc/${perchd}/environ`).split('\0').includes(`DBUS_SYSTEM_BUS_ADDRESS=${address}`);
    check('perchd\'s system bus is the sandbox\'s', private_);
    if (!private_)
        return;
    const system = Gio.DBusConnection.new_for_address_sync(address,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, null, null);
    const node = Gio.DBusNodeInfo.new_for_xml(`<node><interface name="org.freedesktop.login1.Manager">
        <method name="Inhibit"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
        <arg type="s" direction="in"/><arg type="h" direction="out"/></method></interface></node>`);
    const asked = [];
    system.register_object('/org/freedesktop/login1', node.interfaces[0], (c, sender, path, iface, method, parameters, invocation) => {
        asked.push(parameters.deepUnpack());
        const socket = Gio.Socket.new(Gio.SocketFamily.UNIX, Gio.SocketType.STREAM, Gio.SocketProtocol.DEFAULT);
        const fds = Gio.UnixFDList.new();
        fds.append(socket.get_fd());
        invocation.return_value_with_unix_fd_list(new GLib.Variant('(h)', [0]), fds);
    }, null, null);
    system.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
        new GLib.Variant('(su)', ['org.freedesktop.login1', 0]), null, 0, -1, null);
    // Not waited for: perchd calls back into this process.
    const awake = request => Gio.DBus.session.call(h.NAME, '/org/perch/Monitor1', h.NAME, 'SetAwake',
        new GLib.Variant('(s)', [JSON.stringify(request)]), null, 0, 8000, null, (bus, result) => {
            try {
                bus.call_finish(result);
            } catch (e) {
                check('SetAwake succeeds', false, e.message);
            }
        });
    awake({minutes: 5, screen: false});
    expect('a cup appears', () => state().indicator.cup?.name.startsWith('Keeping the computer awake until '), 6000);
    check('asked of the stand-in once', asked.length === 1 && asked[0][3] === 'block', asked);
    awake(null);
    expect('and goes', () => !state().indicator.cup, 6000);
}
