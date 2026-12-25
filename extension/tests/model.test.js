// Run with: gjs -m extension/tests/model.test.js
import System from 'system';
import {HoverIntent} from '../perch@perch.org/lib/hoverIntent.js';
import * as M from '../perch@perch.org/lib/model.js';

let failures = 0;
let count = 0;

function test(name, body) {
    count++;
    try {
        body();
    } catch (e) {
        failures++;
        print(`FAIL ${name}\n  ${e.message}\n  ${e.stack.split('\n')[1]}`);
    }
}

function eq(actual, expected) {
    const a = JSON.stringify(actual);
    const b = JSON.stringify(expected);
    if (a !== b)
        throw new Error(`expected ${b}, got ${a}`);
}

const GB = 2 ** 30;
const totals = (over = {}) => ({
    cpu: {used: 12, user: 8, system: 4, cores: 12, load: [1, 1, 1]},
    mem_total: 14 * GB, mem_used: 8 * GB, swap_total: 11 * GB, swap_used: 2 * GB,
    disk_total: 466 * GB, disk_used: 284 * GB, disk_read: 1.2e6, disk_write: 344e3,
    net_down: 2.1e6, net_up: 310e3, temp_c: 52.4, battery: {charge_pct: 85, charging: false, watts: 9.4}, awake: null,
    health: {grade: 'good', latency_ms: 24, jitter_ms: 4, loss_pct: 0, dns_ms: 18,
        route: {interface: 'wlan0', vpn: false}, wifi: {ssid: 'Home', signal_pct: 82}},
    ...over,
});

const config = (change = () => {}) => {
    const c = M.parseConfig('{}');
    change(c);
    return c;
};

const entry = (c, kind) => c.bar.items.find(i => i.kind === kind);
const show = (c, ...kinds) => c.bar.items.forEach(i => (i.shown = kinds.includes(i.kind)));

const bar = (t, c = config()) => M.barModel(t, c, M.nextHistory(M.emptyHistory(), t));
const item = (model, kind) => model.flatMap(b => b.items).find(i => i.kind === kind);
const kindsAt = model => Object.fromEntries(model.map(b => [b.position, b.items.filter(i => i.visible).map(i => i.kind)]));
const short = {unit: 'short', decimals: 1};

test('rates use base 1000 and drop useless decimals', () => {
    eq([2.1e6, 310e3, 1500, 3800, 1.2e6, 3000, 12000, 0].map(v => M.formatRate(v, short)),
        ['2.1 M/s', '310 K/s', '1.5 K/s', '3.8 K/s', '1.2 M/s', '3 K/s', '12 K/s', '0 K/s']);
});

test('a rate never shows 1000 of a unit', () => {
    eq(M.formatRate(999949, short), '1 M/s');
    eq(M.formatRate(999400, short), '999 K/s');
    eq(M.formatRate(99960, short), '100 K/s');
    eq(M.formatRate(2.5e9, short), '2.5 G/s');
});

test('units and decimals follow the config', () => {
    eq(M.formatRate(1500, {unit: 'bytes', decimals: 1}), '1.5 KB/s');
    eq(M.formatRate(1500, {unit: 'bits', decimals: 1}), '12 Kb/s');
    eq(M.formatRate(2.1e6, {unit: 'bits', decimals: 1}), '16.8 Mb/s');
    eq(M.formatRate(1234, {unit: 'short', decimals: 2}), '1.23 K/s');
    eq(M.formatRate(1700, {unit: 'short', decimals: 0}), '2 K/s');
    eq(M.formatRate(NaN, short), '0 K/s');
});

test('the reserved width grows with unit and decimals', () => {
    eq(M.widestRate(short), '88.8 M/s');
    eq(M.widestRate({unit: 'bytes', decimals: 2}), '88.88 MB/s');
    eq(M.widestRate({unit: 'bits', decimals: 0}), '888 Mb/s');
});

test('amber and red start at the limit', () => {
    const limit = {amber: 80, red: 90};
    eq([79, 80, 89, 90].map(v => M.level(v, limit)), ['normal', 'amber', 'amber', 'red']);
});

test('the default bar is one button on the right with CPU, RAM, ring and network', () => {
    const model = bar(totals());
    eq(kindsAt(model), {right: ['cpu', 'ram', 'ring', 'network']});
    eq([item(model, 'cpu').word, item(model, 'cpu').icon, item(model, 'cpu').value], ['CPU', null, '12%']);
    eq(item(model, 'ram').value, '57%');
    eq([item(model, 'network').down, item(model, 'network').up, item(model, 'network').arrows], ['2.1 MB/s', '310 KB/s', true]);
    eq([model[0].visible, model[0].cup], [true, null]);
    eq(model[0].name, 'System monitor: CPU 12%, RAM 57%, internet health good, download 2.1 MB/s, upload 310 KB/s');
});

test('swap appears from swap_above and takes its own limits', () => {
    const at = used => item(bar(totals({swap_total: 100, swap_used: used})), 'swap');
    eq([at(49).visible, at(50).visible, at(50).level, at(80).level], [false, true, 'amber', 'red']);
    eq(item(bar(totals({swap_total: 0, swap_used: 0})), 'swap').visible, false);
});

test('the level matches the rounded number on screen', () => {
    const at = used => item(bar(totals({cpu: {used}})), 'cpu');
    eq([at(79.6).value, at(79.6).level], ['80%', 'amber']);
    eq([at(95).value, at(95).level], ['95%', 'red']);
});

test('no data means dashes, grey ring, and no swap, temperature or battery', () => {
    const c = config(x => show(x, 'cpu', 'swap', 'ring', 'network', 'temperature', 'battery'));
    const model = bar(null, c);
    eq(item(model, 'cpu').value, '—');
    eq([item(model, 'network').down, item(model, 'network').up], ['—', '—']);
    eq([item(model, 'ring').meter.fraction, item(model, 'ring').meter.color], [0, null]);
    eq(['swap', 'temperature', 'battery'].map(k => item(model, k).visible), [false, false, false]);
    eq(model[0].name, 'System monitor');
});

test('zero totals do not divide by zero', () => {
    eq(item(bar(totals({mem_total: 0, mem_used: 0})), 'ram').value, '—');
});

test('each style picks its parts, and the icon and name are the item\'s own', () => {
    const parts = (style, icon, name) => {
        const i = item(bar(totals(), config(c => Object.assign(entry(c, 'cpu'), {style, icon, name}))), 'cpu');
        return [i.icon, i.word, i.meter?.type ?? null, i.value];
    };
    eq(parts('label', false, false), [null, null, null, '12%']);
    eq(parts('label', true, false), ['cpu', null, null, '12%']);
    eq(parts('label', false, true), [null, 'CPU', null, '12%']);
    eq(parts('label', true, true), ['cpu', 'CPU', null, '12%']);
    eq(parts('ring-percent', true, false), ['cpu', null, 'ring', '12%']);
    eq(parts('ring', false, true), [null, 'CPU', 'ring', null]);
    eq(parts('bar', false, false), [null, null, 'bar', null]);
    eq(parts('graph', true, true), ['cpu', 'CPU', 'graph', '12%']);
});

test('the disk is its percentage alone', () => {
    const disk = item(bar(totals(), config(c => (entry(c, 'disk').shown = true))), 'disk');
    eq([disk.word, disk.icon, disk.meter, disk.value, disk.io], ['DISK', null, null, '61%', undefined]);
});

test('temperature and battery show their reading, or nothing', () => {
    const c = config(x => show(x, 'temperature', 'battery'));
    const model = bar(totals(), c);
    eq([item(model, 'temperature').value, item(model, 'temperature').icon, item(model, 'temperature').word], ['52 °C', 'temperature', null]);
    eq([item(model, 'battery').value, item(model, 'battery').icon], ['85%', 'battery']);
    eq(model[0].name, 'System monitor: Temperature 52 °C, Battery 85%');
    const charging = bar(totals({battery: {charge_pct: 40.6, charging: true}}), c);
    eq([item(charging, 'battery').value, item(charging, 'battery').icon], ['41%', 'charging']);
    eq(charging[0].name, 'System monitor: Temperature 52 °C, Battery 41%, charging');
    const bare = bar(totals({temp_c: null, battery: null}), c);
    eq([kindsAt(bare), bare[0].visible, bare[0].plain], [{right: []}, true, true]);
    const worded = bar(totals(), config(x => {
        show(x, 'temperature', 'battery');
        x.bar.items.forEach(i => Object.assign(i, {name: true, icon: false, style: 'ring'}));
    }));
    eq(['temperature', 'battery'].map(k => [item(worded, k).word, item(worded, k).icon, item(worded, k).meter]),
        [['TEMP', null, null], ['BAT', null, null]]);
});

test('changing a parsed config leaves the defaults alone', () => {
    config(c => (c.bar.items[0].shown = false));
    eq(M.DEFAULT_CONFIG.bar.items[0].shown, true);
});

test('config order is bar order within each position, and positions read left to right', () => {
    const c = config(x => {
        x.bar.items.reverse();
        entry(x, 'network').position = 'left';
        entry(x, 'cpu').position = 'left';
        entry(x, 'ram').position = 'center';
    });
    eq(bar(totals(), c).map(b => [b.position, b.items.map(i => i.kind)]),
        [['left', ['network', 'cpu']], ['center', ['ram']], ['right', ['ring', 'swap']]]);
});

test('each button speaks its own items', () => {
    const c = config(x => (entry(x, 'cpu').position = 'left'));
    eq(bar(totals(), c)[0].name, 'System monitor: CPU 12%');
});

test('the cup is at the right end of the rightmost position in use', () => {
    const awake = {until: null, screen: false};
    const at = (change, over = {}) => bar(totals({awake, ...over}), config(change))
        .map(b => [b.position, b.cup !== null, b.visible]);
    // The cup is a button of its own, so no icon joins it.
    eq(bar(totals({awake}), config(c => show(c))).map(b => [b.cup !== null, b.plain]), [[true, false]]);
    eq(at(() => {}), [['right', true, true]]);
    eq(at(c => c.bar.items.forEach(i => (i.position = 'left'))), [['left', true, true]]);
    eq(at(c => {
        c.bar.items.forEach(i => (i.position = 'left'));
        entry(c, 'ram').position = 'center';
    }), [['left', false, true], ['center', true, true]]);
    // A position whose items all lack a reading is not in use.
    eq(at(c => {
        show(c, 'cpu', 'battery');
        entry(c, 'cpu').position = 'left';
    }, {battery: null}), [['left', true, true], ['right', false, false]]);
    eq(at(c => show(c)), [['right', true, true]]);
});

test('the cup says until when', () => {
    const until = new Date(2027, 0, 5, 14, 5).getTime() / 1000;
    eq(M.awakeText({until, screen: false}), 'Keeping the computer awake until 14:05');
    eq(M.awakeText({until, screen: true}, '12h'), 'Keeping the computer awake until 2:05 PM, screen on');
    eq(M.awakeText({until: new Date(2027, 0, 5, 0, 30).getTime() / 1000, screen: false}, '12h'), 'Keeping the computer awake until 12:30 AM');
    eq(M.awakeText({until: null, screen: false}), 'Keeping the computer awake until you turn it off');
    const model = bar(totals({awake: {until, screen: false}}));
    eq([model[0].cup, model[0].name.endsWith('upload 310 KB/s, Keeping the computer awake until 14:05')],
        ['Keeping the computer awake until 14:05', true]);
});

test('there is always a button: Perch\'s icon when no item has anything to show', () => {
    eq(bar(totals(), config(c => show(c))),
        [{position: 'right', items: [], cup: null, plain: true, visible: true, name: 'System monitor'}]);
    const buttons = (change, t) => bar(t, config(change)).map(b => [b.position, b.visible, b.plain]);
    // Only readings the machine lacks, or that the daemon is not there to give.
    const sensors = c => {
        show(c, 'temperature', 'battery');
        entry(c, 'temperature').position = 'left';
        entry(c, 'battery').position = 'center';
    };
    eq(buttons(sensors, null), [['left', false, false], ['center', true, true]]);
    eq(buttons(sensors, totals({temp_c: null, battery: null})), [['left', false, false], ['center', true, true]]);
    eq(buttons(sensors, totals({battery: null})), [['left', true, false], ['center', false, false]]);
    // Swap under its threshold counts as nothing to show.
    eq(buttons(c => show(c, 'swap'), totals()), [['right', true, true]]);
    // Dashes are something to click.
    eq(buttons(c => show(c, 'cpu'), null), [['right', true, false]]);
});

test('ring follows the chosen measure', () => {
    const ring = (mode, over) => {
        const t = totals(over);
        return item(bar(t, config(c => (c.ring = mode))), 'ring').meter;
    };
    const health = h => ({health: {...totals().health, ...h}});
    eq(ring('health', health({grade: 'fair'})).color, M.COLORS.amber);
    eq(ring('health', health({grade: 'poor'})).color, M.COLORS.red);
    eq(ring('health', health({grade: 'unknown'})).fraction, 0);
    eq([ring('latency', health({latency_ms: 100})).fraction, ring('latency', health({latency_ms: 100})).color], [0.5, M.COLORS.amber]);
    eq(ring('latency', health({latency_ms: null})).fraction, 0);
    eq(ring('wifi', health({wifi: {ssid: 'x', signal_pct: 40}})).color, M.COLORS.amber);
    eq(ring('wifi', health({wifi: null})).fraction, 0);
    eq(ring('bandwidth', {net_down: 1e6, net_up: 0}).fraction, 1);
});

test('graph history keeps the last samples and restarts after a gap', () => {
    let h = M.emptyHistory();
    for (let used = 1; used <= 10; used++)
        h = M.nextHistory(h, totals({cpu: {used}}));
    eq(h.cpu.map(Math.round), [3, 4, 5, 6, 7, 8, 9, 10]);
    eq(M.nextHistory(h, null).cpu, []);
});

test('each item but swap gets a pill; ring and network share one when they are neighbours', () => {
    const groups = kinds => M.hoverGroups(kinds).map(g => [g.panel, ...g.indexes]);
    eq(groups(['cpu', 'ram', 'swap', 'disk', 'ring', 'network', 'temperature', 'battery']),
        [['cpu', 0], ['memory', 1], [null, 2], ['disk', 3], ['network', 4, 5], ['temperature', 6], ['battery', 7]]);
    eq(groups(['network', 'ring']), [['network', 0, 1]]);
    eq(groups(['ring', 'cpu', 'network']), [['network', 0], ['cpu', 1], ['network', 2]]);
});

const app = over => ({name: 'Firefox', protected: null, cpu: 4.14, memory: 3 * GB, disk: 48e3, down: 1.8e6, up: 96e3, ids: ['1:1'], ...over});
const rows = (...apps) => apps.map((a, i) => ({key: `${i}:1`, app: a, state: 'stop', label: 'Stop'}));
const list = (panel, r, t = totals(), failed = false, c = config()) => M.listModel(t, panel, r, failed, c);

test('each list panel says what it totals and what each app uses', () => {
    const cpu = list('cpu', rows(app({name: ' editor'})));
    eq([cpu.title, cpu.value, cpu.legend, cpu.empty], ['CPU', '12%', [], null]);
    eq(cpu.rows[0], {key: '0:1', ids: ['1:1'], letter: 'E', hue: cpu.rows[0].hue, name: ' editor',
        value: '4.1%', split: null, protected: null, state: 'stop', label: 'Stop'});
    const memory = list('memory', rows(app()));
    eq([memory.title, memory.value, memory.rows[0].value], ['Memory', '8.0 GB of 14.0 GB', '3.0 GB']);
    const disk = list('disk', rows(app()));
    eq([disk.title, disk.value, disk.legend, disk.rows[0].value],
        ['Disk', '1.5 MB/s', ['Read 1.2 MB/s', 'Write 344 KB/s'], '48 KB/s']);
    const net = list('network', rows(app()));
    eq([net.title, net.value, net.legend, net.rows[0].value, net.rows[0].split],
        ['Network', '2.4 MB/s', ['Down 2.1 MB/s', 'Up 310 KB/s'], '1.9 MB/s',
            {text: '↓ 1.8 MB/s   ↑ 96 KB/s', spoken: 'Down 1.8 MB/s, up 96 KB/s'}]);
});

test('an app keeps its badge colour', () => {
    const [a, b] = list('cpu', rows(app(), app())).rows;
    eq([a.hue === b.hue, a.hue >= 0 && a.hue < 8], [true, true]);
});

test('a list panel says what it is waiting for, or why it has nothing', () => {
    eq(['cpu', 'memory', 'disk', 'network'].map(p => list(p, []).empty),
        ['No apps to show', 'No apps to show', 'No apps are using the disk', 'No apps are using the internet']);
    eq(list('disk', null).empty, 'Measuring…');
    eq(list('network', null, totals(), true).empty, 'Could not list the apps');
    eq(list('cpu', rows(app()), null).empty, 'Waiting for Perch…');
    eq(list('cpu', rows(app()), null).rows, []);
});

test('the health side of the network panel', () => {
    const good = M.healthModel(totals(), config());
    eq(good.grade, {label: 'Good', segment: 0});
    eq(good.facts.map(f => f.value), ['24 ms', '4 ms', '0.0%', '18 ms', 'Direct (wlan0)', 'Home · 82% strong']);
    eq([good.facts[0].title, good.facts[0].level], ['Latency (to 1.1.1.1)', 'normal']);
    const health = {grade: 'unknown', latency_ms: null, jitter_ms: null, loss_pct: null, dns_ms: null,
        route: {interface: 'tun0', vpn: true}, wifi: null};
    const bare = M.healthModel(totals({health}), config(c => (c.probe.enabled = false)));
    eq(bare.grade, {label: 'Unknown', segment: null});
    eq(bare.facts.map(f => f.value), ['—', '—', '—', '—', 'Via VPN (tun0)', '—']);
    eq(bare.facts[0].title, 'Latency (checks are off)');
    eq(M.healthModel(totals({health: {grade: 'poor', latency_ms: 240}}), config()).facts[0].level, 'red');
});

const hardware = (over = {}) => ({
    sensors: [{label: 'Fan', kind: 'fan', value: 2400}, {label: 'Processor', kind: 'temperature', value: 52.4}],
    drives: [{name: 'nvme0n1', temp_c: 41}],
    batteries: [{name: 'BAT0', state: 'discharging', charge_pct: 85, health_pct: 89.2, cycles: 392, watts: 9.4,
        seconds_left: 14400, full_wh: 40.3, design_wh: 45.1, volts: 12.6, temp_c: 31, technology: 'Li-poly'}],
    ...over,
});
const facts = (panel, h, t = totals()) => M.detailModel(t, panel, h).facts.map(f => `${f.title}: ${f.value}`);

test('the temperature panel lists what the machine reports', () => {
    const model = M.detailModel(totals(), 'temperature', hardware());
    eq([model.title, model.value, model.empty], ['Temperature', '52 °C', null]);
    eq(facts('temperature', hardware()), ['Processor: 52 °C', 'Fan: 2400 rpm', 'Drive: 41 °C', 'Battery: 31 °C']);
    // Sensors that already cover the drive and the battery are not repeated.
    const named = hardware({sensors: ['SSD', 'Battery'].map(label => ({label, kind: 'temperature', value: 40}))});
    eq(facts('temperature', named), ['SSD: 40 °C', 'Battery: 40 °C']);
    eq(M.detailModel(totals(), 'temperature', hardware({sensors: [], drives: [], batteries: []})).empty, 'Nothing reported');
});

test('the battery panel leaves out what is not reported', () => {
    eq(M.detailModel(totals(), 'battery', hardware()).value, '85%');
    eq(facts('battery', hardware()), ['State: On battery', 'Time left: About 4 h', 'Health: 89% of new',
        'Charge cycles: 392', 'Power: 9.4 W', 'Full charge: 40.3 of 45.1 Wh', 'Voltage: 12.6 V', 'Temperature: 31 °C', 'Type: Li-poly']);
    const live = watts => totals({battery: {charge_pct: 85, charging: false, watts}});
    eq([facts('battery', hardware(), live(21)).filter(f => f.startsWith('Power')),
        facts('battery', hardware(), live(null)).filter(f => f.startsWith('Power'))], [['Power: 21.0 W'], []]);
    const bare = {name: 'BAT0', state: 'unknown', charge_pct: 50, seconds_left: null};
    eq(facts('battery', hardware({batteries: [bare]}), live(null)), []);
    const charging = {name: 'BAT1', state: 'charging', seconds_left: 5400};
    eq(facts('battery', hardware({batteries: [charging]}), live(null)), ['State: Charging', 'Full in: About 1 h 30 min']);
    eq(facts('battery', hardware({batteries: [bare, {...charging, seconds_left: 1500, watts: 3}]}), live(21)),
        ['Power: 21.0 W', 'BAT1: State: Charging', 'BAT1: Full in: About 25 min']);
    eq(M.detailModel(totals({battery: {charge_pct: 60, charging: true}}), 'battery', hardware()).value, '60%, charging');
});

test('a detail panel says it is reading, or that it could not', () => {
    eq([M.detailModel(totals(), 'battery', undefined).empty, M.detailModel(totals(), 'battery', null).empty],
        ['Reading…', 'Could not read the details']);
    eq(M.detailModel(null, 'temperature', undefined).value, '—');
});

const series = last => [...Array(119).fill(null), last];
const historyText = JSON.stringify({
    range: 'five-minutes', cpu: [1, 2, 3], mem_used: [4], mem_cached: [], disk_read: [5], disk_write: [6],
    net_down: [7], net_up: [8], battery_watts: [9], apps: [{name: 'x'}], threads: [[1]],
    temperatures: [{label: 'SSD', values: [30]}, {label: 'Processor', values: [50]}],
});

test('a history keeps only the drawn series, padded to 120 points', () => {
    const h = M.parseHistory(historyText);
    eq(Object.keys(h), ['cpu', 'memory', 'disk', 'write', 'network', 'up', 'temperature', 'battery']);
    eq(Object.values(h).map(v => [v.length, v.at(-1)]),
        [[120, 3], [120, 4], [120, 5], [120, 6], [120, 7], [120, 8], [120, 50], [120, 9]]);
    eq(h.cpu.slice(-4), [null, 1, 2, 3]);
    const long = M.parseHistory(JSON.stringify({cpu: Array.from({length: 130}, (_, i) => i)}));
    eq([long.cpu.length, long.cpu[0], long.temperature], [120, 10, series(null)]);
    eq([M.parseHistory('{}'), M.parseHistory('nonsense')], [null, null]);
});

test('a graph scrolls with time, not with the number of readings', () => {
    const at = (graph, used, now) => M.advanceGraph(graph, totals({cpu: {used}}), now);
    let g = M.makeGraph(M.parseHistory(historyText), 1000);
    g = at(g, 10, 1001);
    eq([g.series.cpu.slice(-3), g.end], [[1, 2, 10], 1000]);
    g = at(g, 20, 1002.6);
    eq([g.series.cpu.slice(-3), g.end], [[2, 10, 20], 1002.5]);
    g = at(g, 30, 1013);
    eq([g.series.cpu.slice(-6), g.end], [[10, 20, 30, 30, 30, 30], 1012.5]);
    eq(g.series.cpu.length, 120);
    eq(at(g, 1, 1e6).series.cpu, Array(120).fill(1));
});

test('the battery\'s watts continue its graph, and no reading leaves a gap', () => {
    const g = M.makeGraph(M.parseHistory(historyText), 0);
    const later = M.advanceGraph(g, totals({temp_c: null, battery: {charge_pct: 85, charging: false, watts: 12}}), 5);
    eq([later.series.battery.slice(-3), later.series.temperature.slice(-3)], [[9, 12, 12], [50, null, null]]);
    eq(M.advanceGraph(g, totals({battery: null}), 5).series.battery.slice(-3), [9, null, null]);
    eq(M.advanceGraph(g, null, 5), g);
    eq(M.advanceGraph(M.makeGraph(null, 0), totals(), 1).series.cpu, series(12));
});

test('each panel draws its own lines on its own scale', () => {
    const g = M.advanceGraph(M.makeGraph(null, 0), totals(), 0);
    const of = (panel, theme = 'dark') => M.graphModel(g, panel, totals(), theme);
    eq(['cpu', 'memory', 'disk', 'network', 'temperature', 'battery'].map(p => of(p).lines.length), [1, 1, 2, 2, 1, 1]);
    eq([of('cpu').max, of('memory').max, of('temperature').max], [46, 14 * GB, 100]);
    eq([of('disk').max, of('network').max], [1.32e6, 2.31e6]);
    eq(of('disk').lines.map(l => l.values.at(-1)), [1.2e6, 344e3]);
    eq([of('cpu').lines[0].color, of('cpu', 'light').lines[0].color], ['#69aefc', '#1f69c8']);
    eq(M.graphModel(M.advanceGraph(g, totals({cpu: {used: 99}}), 0), 'cpu', totals(), 'dark').max, 100);
});

test('the new settings have the contract\'s defaults and survive a round trip', () => {
    const d = config();
    eq([d.theme, d.confirm_stop, d.bar.top_apps, d.network.unit, d.bar.position, d.network.arrows],
        ['system', true, 8, 'bytes', undefined, undefined]);
    eq(d.bar.items.map(i => [i.kind, i.shown, i.icon, i.name, i.position].join(' ')), [
        'cpu true false true right', 'ram true false true right', 'swap true false true right', 'disk false false true right',
        'ring true false false right', 'network true true false right', 'temperature false true false right',
        'battery false true false right',
    ]);
    const c = M.parseConfig(JSON.stringify({theme: 'light', confirm_stop: false,
        bar: {top_apps: 3, items: [{kind: 'cpu', shown: true, style: 'graph', icon: true, name: false, position: 'left'}]},
        network: {unit: 'short'}}));
    eq([c.theme, c.confirm_stop, c.bar.top_apps, c.network.unit], ['light', false, 3, 'short']);
    eq(c.bar.items, [{kind: 'cpu', shown: true, style: 'graph', icon: true, name: false, position: 'left'}]);
});

test('out of range settings are pulled back as the daemon would', () => {
    const at = top => M.parseConfig(JSON.stringify({bar: {top_apps: top}})).bar.top_apps;
    eq([at(0), at(1), at(20), at(99), at(2.4), at('5')], [8, 1, 20, 20, 2, 8]);
    eq(at(-3), 1);
    const c = M.parseConfig('{"theme": "blue", "bar": {"items": [{"kind": "network", "shown": true, "style": "value", "position": "top"}]}}');
    eq([c.theme, c.bar.items[0].style, c.bar.items[0].position, c.bar.items[0].icon], ['system', 'label', 'right', true]);
});

test('system follows the desktop, the others do not', () => {
    eq(['default', 'prefer-light', 'prefer-dark'].map(s => M.resolveTheme('system', s)), ['light', 'light', 'dark']);
    eq([M.resolveTheme('light', 'prefer-dark'), M.resolveTheme('dark', 'default')], ['light', 'dark']);
});

test('sizes use 1024 steps like the window', () => {
    eq([0, 900, 480 * 2 ** 20, 3.7 * GB, 120 * GB, NaN].map(M.formatBytes),
        ['0 B', '900 B', '480 MB', '3.7 GB', '120 GB', '0 B']);
});

test('bad input from the bus is rejected or repaired', () => {
    eq(M.parseTopApps('{"apps": [null, {"name": "a"}, {"name": "b", "ids": []}, {"name": "c", "ids": ["1:1"]}]}').map(a => a.name), ['c']);
    eq([M.parseTopApps('7'), M.parseStopResults('{}'), M.parseStopResults('nonsense')], [null, null, null]);
    eq([M.parseTotals(''), M.parseTotals('{}'), M.parseTotals('nonsense'), M.parseConfig('[1]')], [null, null, null, null]);
    eq([M.parseHardware('{}'), M.parseHardware('{"sensors": [], "batteries": []}') !== null], [null, true]);
    const c = M.parseConfig('{"bar": {"swap_above": 10, "items": "x"}, "limits": {"cpu": {"amber": 5}}}');
    eq([c.bar.swap_above, c.bar.items.length, c.limits.cpu], [10, 8, {amber: 5, red: 95}]);
});

test('only a top-level start_at_login = false stops the daemon being started', () => {
    eq(['', 'refresh_secs = 2', 'start_at_login = true', '[bar]\nstart_at_login = false', '# start_at_login = false']
        .map(M.startsAtLogin), [true, true, true, true, true]);
    eq(['start_at_login = false', 'accent = "#fff"\n  start_at_login=false # off\n\n[bar]\nhide_labels = true']
        .map(M.startsAtLogin), [false, false]);
});

function hover() {
    const log = [];
    const timers = new Map();
    const delays = [];
    let next = 1;
    let allow = true;
    const intent = new HoverIntent({
        open: anchor => (log.push(`open ${anchor}`), allow),
        close: () => log.push('close'),
        schedule: (delay, fn) => (delays.push(delay), timers.set(next, fn), next++),
        cancel: id => timers.delete(id),
    });
    const elapse = () => {
        for (const [id, fn] of [...timers]) {
            timers.delete(id);
            fn();
        }
    };
    return {intent, log, elapse, delays, timers, refuse: () => (allow = false)};
}

test('hover opens after the delay, and leaving early does nothing', () => {
    const {intent, log, elapse} = hover();
    intent.anchor('net', true);
    eq(log, []);
    intent.anchor('net', false);
    elapse();
    eq(log, []);
    intent.anchor('net', true);
    elapse();
    eq(log, ['open net']);
});

test('the pointer can travel from the bar into the panel', () => {
    const {intent, log, elapse} = hover();
    intent.anchor('net', true);
    elapse();
    intent.anchor('net', false);
    intent.panel(true);
    elapse();
    eq(log, ['open net']);
    intent.panel(false);
    elapse();
    eq(log, ['open net', 'close']);
});

test('dismiss closes at once and stays closed', () => {
    const {intent, log, elapse} = hover();
    intent.anchor('net', true);
    elapse();
    intent.dismiss();
    intent.anchor('net', false);
    elapse();
    eq(log, ['open net', 'close']);
});

test('a refused open is retried on the next hover', () => {
    const {intent, log, elapse, refuse} = hover();
    refuse();
    intent.anchor('net', true);
    elapse();
    intent.anchor('net', false);
    elapse();
    eq(log, ['open net']);
});

const opened = (anchor = 'cpu') => {
    const h = hover();
    h.intent.anchor(anchor, true);
    h.elapse();
    return h;
};

test('moving to another item while open switches the panel', () => {
    const {intent, log, elapse, delays} = opened();
    intent.anchor('cpu', false);
    intent.anchor('ram', true);
    eq(intent.shown, 'cpu');
    elapse();
    eq([log, intent.shown], [['open cpu', 'open ram'], 'ram']);
    eq(delays, [250, 300, 150]);
});

test('the pointer may arrive on the next item before leaving the last', () => {
    const {intent, log, elapse} = opened();
    intent.anchor('ram', true);
    intent.anchor('cpu', false);
    elapse();
    eq(log, ['open cpu', 'open ram']);
});

test('a quick pass over items opens only the one rested on', () => {
    const {intent, log, elapse, timers} = hover();
    for (const item of ['cpu', 'ram', 'net']) {
        intent.anchor(item, true);
        eq(timers.size, 1);
        if (item !== 'net')
            intent.anchor(item, false);
    }
    eq(log, []);
    elapse();
    eq(log, ['open net']);
});

test('passing over others and coming back changes nothing', () => {
    const {intent, log, elapse, timers} = opened();
    for (const item of ['ram', 'net']) {
        intent.anchor(item, true);
        intent.anchor(item, false);
    }
    intent.anchor('cpu', true);
    eq(timers.size, 0);
    elapse();
    eq(log, ['open cpu']);
});

test('the open panel stays when the pointer goes into it after brushing another item', () => {
    const {intent, log, elapse} = opened();
    intent.anchor('cpu', false);
    intent.anchor('ram', true);
    intent.anchor('ram', false);
    intent.panel(true);
    elapse();
    eq([log, intent.shown], [['open cpu'], 'cpu']);
});

test('a switch that is refused closes the old panel', () => {
    const {intent, log, elapse, refuse} = opened();
    refuse();
    intent.anchor('ram', true);
    elapse();
    eq([log, intent.shown], [['open cpu', 'open ram', 'close'], null]);
});

test('a pinned panel ignores the pointer until dismissed', () => {
    const {intent, log, elapse} = hover();
    intent.pin('cpu');
    eq([log, intent.pinned], [['open cpu'], true]);
    intent.anchor('ram', true);
    intent.anchor('ram', false);
    intent.panel(true);
    intent.panel(false);
    elapse();
    eq(log, ['open cpu']);
    intent.pin('ram');
    eq(log, ['open cpu', 'open ram']);
    intent.dismiss();
    eq([log.at(-1), intent.pinned, intent.shown], ['close', false, null]);
});

test('a refused pin pins nothing', () => {
    const {intent, log, refuse} = hover();
    refuse();
    intent.pin('cpu');
    eq([log, intent.pinned, intent.shown], [['open cpu'], false, null]);
});

print(`${count - failures}/${count} tests passed`);
System.exit(failures ? 1 : 0);
