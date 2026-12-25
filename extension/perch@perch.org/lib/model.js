// Pure: turns the daemon's JSON and the config into what the bar and the hover panels show.
// No gi imports, so the gjs tests can load it outside the shell.

export const COLORS = {
    cpu: '#78aeed',
    ram: '#dc8add',
    swap: '#b4a0ff',
    disk: '#5bc8af',
    good: '#5bc8af',
    amber: '#f5c211',
    red: '#ff5c4d',
};

export const POSITIONS = ['left', 'center', 'right'];
const STYLES = ['label', 'ring-percent', 'ring', 'bar', 'graph'];

const DASH = '—';
const GRAPH_POINTS = 8;
// Floors, so that an idle link or disk does not draw its noise at full scale.
const NET_PEAK_FLOOR = 125e3;
const DISK_PEAK_FLOOR = 1e6;

// As BarItem::new in crates/proto: which parts an item has unless the config says otherwise.
const barItem = (kind, shown) => ({
    kind,
    shown,
    style: 'label',
    icon: ['network', 'temperature', 'battery'].includes(kind),
    name: ['cpu', 'ram', 'swap', 'disk'].includes(kind),
    position: 'right',
});

export const DEFAULT_CONFIG = {
    refresh_secs: 2,
    theme: 'system',
    confirm_stop: true,
    accent: '#3584e4',
    bar: {
        items: [
            ...['cpu', 'ram', 'swap'].map(kind => barItem(kind, true)),
            barItem('disk', false),
            ...['ring', 'network'].map(kind => barItem(kind, true)),
            ...['temperature', 'battery'].map(kind => barItem(kind, false)),
        ],
        swap_above: 50,
        top_apps: 8,
    },
    network: {two_lines: true, unit: 'bytes', decimals: 1},
    ring: 'health',
    limits: {
        cpu: {amber: 80, red: 95},
        ram: {amber: 80, red: 90},
        swap: {amber: 50, red: 80},
        disk: {amber: 85, red: 95},
        latency_ms: {amber: 80, red: 200},
    },
    probe: {enabled: true, target: '1.1.1.1:443'},
};

const isObject = v => typeof v === 'object' && v !== null && !Array.isArray(v);

function parse(text) {
    try {
        return JSON.parse(text);
    } catch {
        return null;
    }
}

function merge(base, over) {
    if (!isObject(base)) {
        const value = typeof over === typeof base && Array.isArray(over) === Array.isArray(base) ? over : base;
        // A copy, so no caller can change DEFAULT_CONFIG through the result.
        return Array.isArray(value) ? JSON.parse(JSON.stringify(value)) : value;
    }
    const out = {};
    for (const key of Object.keys(base))
        out[key] = merge(base[key], isObject(over) ? over[key] : undefined);
    return out;
}

export function parseConfig(text) {
    const raw = parse(text);
    if (!isObject(raw))
        return null;
    const config = merge(DEFAULT_CONFIG, raw);
    config.bar.items = config.bar.items.filter(isObject).map(item => {
        const usual = barItem(item.kind, item.shown === true);
        return {
            ...usual,
            style: STYLES.includes(item.style) ? item.style : usual.style,
            icon: typeof item.icon === 'boolean' ? item.icon : usual.icon,
            name: typeof item.name === 'boolean' ? item.name : usual.name,
            position: POSITIONS.includes(item.position) ? item.position : usual.position,
        };
    });
    // The daemon repairs these too; this covers an older one.
    config.bar.top_apps = Math.min(20, Math.max(1, Math.round(config.bar.top_apps) || DEFAULT_CONFIG.bar.top_apps));
    if (!['system', 'light', 'dark'].includes(config.theme))
        config.theme = DEFAULT_CONFIG.theme;
    return config;
}

/** `system` follows org.gnome.desktop.interface color-scheme, where the Light setting reads `default`. */
export function resolveTheme(theme, colorScheme) {
    if (theme === 'light' || theme === 'dark')
        return theme;
    return colorScheme === 'prefer-dark' ? 'dark' : 'light';
}

/**
 * Whether config.toml allows starting the daemon: only an explicit top-level
 * `start_at_login = false` turns that off. Top-level keys all come before the first table.
 */
export function startsAtLogin(toml) {
    for (const line of toml.split('\n').map(l => l.trim())) {
        if (line.startsWith('['))
            break;
        if (/^start_at_login\s*=\s*false\s*(#.*)?$/.test(line))
            return false;
    }
    return true;
}

export function parseTotals(text) {
    const t = parse(text);
    return isObject(t) && isObject(t.cpu) && isObject(t.health) ? t : null;
}

export function parseTopApps(text) {
    const list = parse(text)?.apps;
    return Array.isArray(list)
        ? list.filter(a => isObject(a) && typeof a.name === 'string' && Array.isArray(a.ids) && a.ids.length > 0)
        : null;
}

export function parseStopResults(text) {
    const list = parse(text);
    return Array.isArray(list) ? list.filter(isObject) : null;
}

export function parseHardware(text) {
    const hardware = parse(text);
    return isObject(hardware) && Array.isArray(hardware.sensors) && Array.isArray(hardware.batteries) ? hardware : null;
}

/** As many points as `History` has, spread over five minutes. */
export const HISTORY_POINTS = 120;
const POINT_SECS = 300 / HISTORY_POINTS;

/** The newest HISTORY_POINTS values, with gaps where nothing was recorded. */
function points(series) {
    const values = Array.isArray(series) ? series.slice(-HISTORY_POINTS) : [];
    return [...Array(HISTORY_POINTS - values.length).fill(null), ...values.map(v => Number.isFinite(v) ? v : null)];
}

/** The series the panels draw, out of a `History`; everything else in it is dropped. */
export function parseHistory(text) {
    const history = parse(text);
    if (!isObject(history) || !Array.isArray(history.cpu))
        return null;
    // Totals.temp_c is the processor's, so only its series continues it.
    const processor = (Array.isArray(history.temperatures) ? history.temperatures : []).find(t => t?.label === 'Processor');
    return {
        cpu: points(history.cpu),
        memory: points(history.mem_used),
        disk: points(history.disk_read),
        write: points(history.disk_write),
        network: points(history.net_down),
        up: points(history.net_up),
        temperature: points(processor?.values),
        battery: points(history.battery_watts),
    };
}

/** A graph that ends at `now` seconds: `parsed` from parseHistory, or empty until that arrives. */
export function makeGraph(parsed, now) {
    const names = ['cpu', 'memory', 'disk', 'write', 'network', 'up', 'temperature', 'battery'];
    return {end: now, series: parsed ?? Object.fromEntries(names.map(n => [n, points([])]))};
}

/** The graph with what Totals says now. Time decides how far it scrolls, whatever the refresh rate. */
export function advanceGraph({end, series}, totals, now) {
    if (!totals)
        return {end, series};
    const latest = {
        cpu: totals.cpu.used,
        memory: totals.mem_used,
        disk: totals.disk_read,
        write: totals.disk_write,
        network: totals.net_down,
        up: totals.net_up,
        temperature: totals.temp_c,
        battery: totals.battery?.watts,
    };
    const steps = Math.min(HISTORY_POINTS, Math.max(0, Math.floor((now - end) / POINT_SECS)));
    const next = {...series};
    for (const [name, value] of Object.entries(latest)) {
        const v = Number.isFinite(value) ? value : null;
        next[name] = steps
            ? [...series[name], ...Array(steps).fill(v)].slice(-HISTORY_POINTS)
            : [...series[name].slice(0, -1), v ?? series[name].at(-1)];
    }
    return {end: steps ? end + steps * POINT_SECS : end, series: next};
}

// The prototype's colours, light and dark.
const GRAPH_COLORS = {
    cpu: ['#1f69c8', '#69aefc'],
    memory: ['#8a3fa8', '#d592f2'],
    disk: ['#0e7480', '#4fcbd6'],
    write: ['#9a5a00', '#f2c063'],
    network: ['#1f7d45', '#67d68f'],
    up: ['#7a4bc0', '#bda0fb'],
    temperature: ['#b2501a', '#ff9f68'],
    battery: ['#7a6400', '#ead162'],
};

const peak = (floor, ...series) => Math.max(floor, ...series.flat().filter(v => v !== null));

/** The lines of one panel's graph and the value at its top edge. */
export function graphModel(graph, panel, totals, theme) {
    const {series} = graph;
    const names = {disk: ['disk', 'write'], network: ['network', 'up']}[panel] ?? [panel];
    let max = 100;
    if (panel === 'cpu')
        // Room above an idle processor without flattening it to nothing.
        max = Math.min(100, peak(40, series.cpu) * 1.15);
    else if (panel === 'memory')
        max = totals?.mem_total || peak(1, series.memory);
    else if (panel === 'disk')
        max = peak(DISK_PEAK_FLOOR, series.disk, series.write) * 1.1;
    else if (panel === 'network')
        max = peak(NET_PEAK_FLOOR, series.network, series.up) * 1.1;
    else if (panel === 'battery')
        max = peak(10, series.battery) * 1.2;
    const lines = names.map(name => ({values: series[name], color: GRAPH_COLORS[name][theme === 'light' ? 0 : 1]}));
    return {max, lines};
}

const UNITS = {
    short: ['K/s', 'M/s', 'G/s'],
    bytes: ['KB/s', 'MB/s', 'GB/s'],
    bits: ['Kb/s', 'Mb/s', 'Gb/s'],
};

function trimmed(value, decimals) {
    const text = value.toFixed(value < 100 ? decimals : 0);
    return text.includes('.') ? text.replace(/\.?0+$/, '') : text;
}

export function formatRate(bytesPerSec, {unit, decimals}) {
    const units = UNITS[unit] ?? UNITS.bytes;
    let value = (Number.isFinite(bytesPerSec) && bytesPerSec > 0 ? bytesPerSec : 0) / 1000;
    if (unit === 'bits')
        value *= 8;
    let step = 0;
    let text = trimmed(value, decimals);
    while (Number(text) >= 1000 && step < units.length - 1) {
        value /= 1000;
        step++;
        text = trimmed(value, decimals);
    }
    return `${text} ${units[step]}`;
}

/** The widest rate this setting normally produces, used to reserve a fixed width. */
export function widestRate({unit, decimals}) {
    const number = decimals > 0 ? `88.${'8'.repeat(decimals)}` : '888';
    return `${number} ${(UNITS[unit] ?? UNITS.bytes)[1]}`;
}

/** `0 B`, `480 MB`, `3.7 GB`, with 1024 steps as in the window. */
export function formatBytes(value) {
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let scaled = Number.isFinite(value) && value > 0 ? value : 0;
    let unit = 0;
    while (scaled >= 1023.5 && unit < units.length - 1) {
        scaled /= 1024;
        unit++;
    }
    return `${scaled.toFixed(unit >= 3 && scaled < 99.95 ? 1 : 0)} ${units[unit]}`;
}

export function level(value, limit) {
    if (value >= limit.red)
        return 'red';
    return value >= limit.amber ? 'amber' : 'normal';
}

const percent = (used, total) => total > 0 ? Math.min(100, Math.max(0, used / total * 100)) : null;

function percentages(totals) {
    if (!totals)
        return {cpu: null, ram: null, swap: null, disk: null};
    return {
        cpu: percent(totals.cpu.used, 100),
        ram: percent(totals.mem_used, totals.mem_total),
        swap: percent(totals.swap_used, totals.swap_total),
        disk: percent(totals.disk_used, totals.disk_total),
    };
}

export const emptyHistory = () => ({cpu: [], ram: [], swap: [], diskIo: [], netPeak: NET_PEAK_FLOOR});

/** A new history with this sample added. A missing sample starts over. */
export function nextHistory(history, totals) {
    if (!totals)
        return emptyHistory();
    const now = percentages(totals);
    const push = (list, v) => [...list, v ?? 0].slice(-GRAPH_POINTS);
    return {
        cpu: push(history.cpu, now.cpu),
        ram: push(history.ram, now.ram),
        swap: push(history.swap, now.swap),
        diskIo: push(history.diskIo, totals.disk_read + totals.disk_write),
        netPeak: Math.max(NET_PEAK_FLOOR, history.netPeak * 0.98, totals.net_down + totals.net_up),
    };
}

const WORDS = {cpu: 'CPU', ram: 'RAM', swap: 'SWAP', disk: 'DISK', temperature: 'TEMP', battery: 'BAT'};

function graphPoints(kind, history) {
    if (kind !== 'disk')
        return history[kind].map(v => v / 100);
    const peak = Math.max(DISK_PEAK_FLOOR, ...history.diskIo);
    return history.diskIo.map(v => v / peak);
}

const degrees = v => `${Math.round(v)} °C`;

/** One item with a number. The word and the icon are the config's, whatever the style. */
function numberItem(entry, value, over = {}) {
    const {kind} = entry;
    return {
        kind,
        visible: true,
        word: entry.name ? WORDS[kind] : null,
        icon: entry.icon ? kind : null,
        meter: null,
        value,
        level: 'normal',
        ...over,
    };
}

function metricItem(entry, now, config, history) {
    const {kind, style} = entry;
    const raw = now[kind];
    const rounded = raw === null ? null : Math.round(raw);
    const state = rounded === null ? 'normal' : level(rounded, config.limits[kind]);
    const meterType = {'ring-percent': 'ring', ring: 'ring', bar: 'bar', graph: 'graph'}[style] ?? null;
    const text = rounded === null ? DASH : `${rounded}%`;
    return numberItem(entry, style === 'ring' || style === 'bar' ? null : text, {
        visible: kind !== 'swap' || (rounded !== null && raw >= config.bar.swap_above),
        meter: meterType && {
            type: meterType,
            color: COLORS[state] ?? COLORS[kind],
            fraction: (raw ?? 0) / 100,
            points: meterType === 'graph' ? graphPoints(kind, history) : [],
        },
        level: state,
        spoken: rounded === null ? null : `${WORDS[kind]} ${text}`,
    });
}

/** Hidden when the machine gives no reading. */
function temperatureItem(entry, totals) {
    const celsius = totals?.temp_c;
    if (!Number.isFinite(celsius))
        return numberItem(entry, DASH, {visible: false});
    return numberItem(entry, degrees(celsius), {spoken: `Temperature ${degrees(celsius)}`});
}

function batteryItem(entry, totals) {
    const battery = totals?.battery;
    if (!Number.isFinite(battery?.charge_pct))
        return numberItem(entry, DASH, {visible: false});
    const text = `${Math.round(battery.charge_pct)}%`;
    return numberItem(entry, text, {
        icon: entry.icon ? battery.charging ? 'charging' : 'battery' : null,
        spoken: `Battery ${text}${battery.charging ? ', charging' : ''}`,
    });
}

function ringItem(totals, config, history) {
    const health = totals?.health;
    let fraction = 0;
    let color = null;
    if (config.ring === 'latency' && health?.latency_ms != null) {
        const ms = health.latency_ms;
        fraction = ms / config.limits.latency_ms.red;
        color = COLORS[level(ms, config.limits.latency_ms)] ?? COLORS.good;
    } else if (config.ring === 'bandwidth' && totals) {
        fraction = (totals.net_down + totals.net_up) / history.netPeak;
        color = config.accent;
    } else if (config.ring === 'wifi' && health?.wifi) {
        const signal = health.wifi.signal_pct;
        fraction = signal / 100;
        color = signal >= 60 ? COLORS.good : signal >= 35 ? COLORS.amber : COLORS.red;
    } else if (config.ring === 'health') {
        color = {good: COLORS.good, fair: COLORS.amber, poor: COLORS.red}[health?.grade] ?? null;
        fraction = color ? 1 : 0;
    }
    return {
        kind: 'ring',
        visible: true,
        meter: {type: 'ring', color, fraction: Math.min(1, Math.max(0, fraction)), points: []},
        spoken: GRADES[health?.grade] ? `internet health ${health.grade}` : null,
    };
}

function networkItem(entry, totals, config) {
    const down = totals ? formatRate(totals.net_down, config.network) : DASH;
    const up = totals ? formatRate(totals.net_up, config.network) : DASH;
    return {
        kind: 'network',
        visible: true,
        arrows: entry.icon,
        down,
        up,
        spoken: totals ? `download ${down}, upload ${up}` : null,
    };
}

function barItemModel(entry, totals, now, config, history) {
    switch (entry.kind) {
    case 'ring':
        return [ringItem(totals, config, history)];
    case 'network':
        return [networkItem(entry, totals, config)];
    case 'temperature':
        return [temperatureItem(entry, totals)];
    case 'battery':
        return [batteryItem(entry, totals)];
    default:
        return entry.kind in WORDS ? [metricItem(entry, now, config, history)] : [];
    }
}

/** What the cup says. `clock` is org.gnome.desktop.interface clock-format. */
export function awakeText({until, screen}, clock = '24h') {
    let when = 'until you turn it off';
    if (Number.isFinite(until)) {
        const time = new Date(until * 1000);
        const hours = time.getHours();
        const minutes = String(time.getMinutes()).padStart(2, '0');
        when = clock === '12h'
            ? `until ${hours % 12 || 12}:${minutes} ${hours < 12 ? 'AM' : 'PM'}`
            : `until ${String(hours).padStart(2, '0')}:${minutes}`;
    }
    return `Keeping the computer awake ${when}${screen ? ', screen on' : ''}`;
}

/**
 * One entry per button, left to right: the positions that have items, or the cup.
 * `items` matches the shown config items of that position one for one. When no item has
 * anything to show, the rightmost of those positions holds Perch's own icon (`plain`).
 */
export function barModel(totals, config, history, clock) {
    const now = percentages(totals);
    const shown = config.bar.items.filter(i => i.shown);
    const buttons = POSITIONS.map(position => ({
        position,
        items: shown.filter(i => i.position === position).flatMap(e => barItemModel(e, totals, now, config, history)),
    }));
    const seen = buttons.filter(b => b.items.some(i => i.visible));
    const rest = buttons.filter(b => b.items.length).at(-1)?.position ?? 'right';
    const cupAt = totals?.awake ? seen.at(-1)?.position ?? rest : null;
    // There is always a button to open the window from.
    const plainAt = seen.length || cupAt ? null : rest;
    const used = buttons.filter(b => b.items.length || b.position === cupAt || b.position === plainAt);
    return used.map(({position, items}) => {
        const cup = position === cupAt ? awakeText(totals.awake, clock) : null;
        const spoken = [...items.filter(i => i.visible && i.spoken).map(i => i.spoken), ...cup ? [cup] : []];
        const plain = position === plainAt;
        return {
            position,
            items,
            cup,
            plain,
            visible: plain || cup !== null || items.some(i => i.visible),
            name: spoken.length ? `System monitor: ${spoken.join(', ')}` : 'System monitor',
        };
    });
}

const PANELS = {
    cpu: 'cpu', ram: 'memory', disk: 'disk', ring: 'network', network: 'network',
    temperature: 'temperature', battery: 'battery',
};

/**
 * One group per hover pill, or per item without one. `panel` names what hovering it shows.
 * Neighbouring ring and network items share a pill.
 */
export function hoverGroups(kinds) {
    const groups = [];
    for (const [index, kind] of kinds.entries()) {
        const panel = PANELS[kind] ?? null;
        const previous = groups.at(-1);
        if (panel === 'network' && previous?.panel === 'network')
            previous.indexes.push(index);
        else
            groups.push({panel, indexes: [index]});
    }
    return groups;
}

const ms = v => v == null ? DASH : `${Math.round(v)} ms`;
const GRADES = {good: ['Good', 0], fair: ['Fair', 1], poor: ['Poor', 2]};
const letter = name => ([...name.trim()][0] ?? '?').toUpperCase();
// The same app keeps the same badge colour in every panel.
const hue = name => [...name].reduce((sum, c) => (sum * 31 + c.codePointAt(0)) % 8, 0);

/** The internet health half of the network panel. */
export function healthModel(totals, config) {
    const health = totals?.health ?? {};
    const [label, segment] = GRADES[health.grade] ?? ['Unknown', null];
    const {wifi, route} = health;
    const target = config.probe.enabled ? `to ${config.probe.target.replace(/:\d+$/, '')}` : 'checks are off';
    const strength = pct => pct >= 60 ? 'strong' : pct >= 35 ? 'fair' : 'weak';
    return {
        grade: {label, segment},
        facts: [
            {
                title: `Latency (${target})`,
                value: ms(health.latency_ms),
                level: health.latency_ms == null ? 'normal' : level(Math.round(health.latency_ms), config.limits.latency_ms),
            },
            {title: 'Jitter', value: ms(health.jitter_ms)},
            {title: 'Packet loss', value: health.loss_pct == null ? DASH : `${health.loss_pct.toFixed(1)}%`},
            {title: 'DNS lookup', value: ms(health.dns_ms)},
            {title: 'Route', value: route ? `${route.vpn ? 'Via VPN' : 'Direct'} (${route.interface})` : DASH},
            {title: 'Wi-Fi', value: wifi ? `${wifi.ssid} · ${wifi.signal_pct}% ${strength(wifi.signal_pct)}` : DASH},
        ],
    };
}

const LISTS = {cpu: 'CPU', memory: 'Memory', disk: 'Disk', network: 'Network'};
const NONE = {
    cpu: 'No apps to show',
    memory: 'No apps to show',
    disk: 'No apps are using the disk',
    network: 'No apps are using the internet',
};

/**
 * The CPU, memory, disk and network panels. `rows` come from StopList, which keeps their order
 * and Stop state; `failed` says the last GetTopApps got no answer.
 */
export function listModel(totals, panel, rows, failed, config) {
    const rate = v => formatRate(v, config.network);
    let value = DASH;
    let legend = [];
    if (totals && panel === 'cpu') {
        value = `${Math.round(totals.cpu.used)}%`;
    } else if (totals && panel === 'memory') {
        value = `${formatBytes(totals.mem_used)} of ${formatBytes(totals.mem_total)}`;
    } else if (totals && panel === 'disk') {
        value = rate(totals.disk_read + totals.disk_write);
        legend = [`Read ${rate(totals.disk_read)}`, `Write ${rate(totals.disk_write)}`];
    } else if (totals && panel === 'network') {
        value = rate(totals.net_down + totals.net_up);
        legend = [`Down ${rate(totals.net_down)}`, `Up ${rate(totals.net_up)}`];
    }

    let empty = null;
    if (!totals)
        empty = 'Waiting for Perch…';
    else if (!rows)
        empty = failed ? 'Could not list the apps' : 'Measuring…';
    else if (!rows.length)
        empty = NONE[panel];

    // The network's one number is what its rows are ordered by; `split` is what it is made of.
    const number = {
        cpu: app => `${(app.cpu ?? 0).toFixed(1)}%`,
        memory: app => formatBytes(app.memory),
        disk: app => rate(app.disk),
        network: app => rate(app.down + app.up),
    }[panel];
    const split = panel !== 'network' ? () => null : app => ({
        text: `↓ ${rate(app.down)}   ↑ ${rate(app.up)}`,
        spoken: `Down ${rate(app.down)}, up ${rate(app.up)}`,
    });

    return {
        title: LISTS[panel],
        value,
        legend,
        empty,
        rows: (totals && rows || []).map(({key, app, state, label}) => ({
            key,
            ids: app.ids,
            letter: letter(app.name),
            hue: hue(app.name),
            name: app.name,
            value: number(app),
            split: split(app),
            protected: app.protected ?? null,
            state,
            label,
        })),
    };
}

const STATES = {charging: 'Charging', discharging: 'On battery', full: 'Full', 'not-charging': 'Plugged in, not charging'};

function duration(seconds) {
    const minutes = Math.round(seconds / 60);
    const hours = Math.floor(minutes / 60);
    if (!hours)
        return `About ${minutes} min`;
    return minutes % 60 ? `About ${hours} h ${minutes % 60} min` : `About ${hours} h`;
}

// Lines the machine does not report are left out.
const present = facts => facts.filter(([, value]) => value != null).map(([title, value]) => ({title, value: `${value}`}));
const some = (value, format) => value == null ? null : format(value);

// Power is what Totals says now, as the graph does, not what was read when the panel opened.
// The daemon adds several batteries up, so it then has a line of its own.
function batteryFacts(hardware, watts) {
    const several = hardware.batteries.length > 1;
    const power = ['Power', some(watts, v => `${v.toFixed(1)} W`)];
    const facts = hardware.batteries.flatMap(b => present([
        ['State', STATES[b.state]],
        [b.state === 'charging' ? 'Full in' : 'Time left', some(b.seconds_left, duration)],
        ['Health', some(b.health_pct, v => `${Math.round(v)}% of new`)],
        ['Charge cycles', b.cycles],
        ...several ? [] : [power],
        ['Full charge', b.full_wh != null && b.design_wh != null ? `${b.full_wh.toFixed(1)} of ${b.design_wh.toFixed(1)} Wh` : null],
        ['Voltage', some(b.volts, v => `${v.toFixed(1)} V`)],
        ['Temperature', some(b.temp_c, degrees)],
        ['Type', b.technology],
    ]).map(f => several ? {...f, title: `${b.name}: ${f.title}`} : f));
    return several ? [...present([power]), ...facts] : facts;
}

function temperatureFacts(hardware) {
    const sensors = [...hardware.sensors].sort((a, b) => (a.kind === 'fan') - (b.kind === 'fan'));
    const has = (...words) => sensors.some(s => words.some(w => s.label.startsWith(w)));
    const facts = sensors.map(s => [s.label, s.kind === 'fan' ? `${Math.round(s.value)} rpm` : degrees(s.value)]);
    // The drive and the battery report their own where no sensor does.
    if (!has('SSD', 'Disk', 'Drive'))
        facts.push(...(hardware.drives ?? []).map(d => ['Drive', some(d.temp_c, degrees)]));
    if (!has('Battery'))
        facts.push(...hardware.batteries.map(b => ['Battery', some(b.temp_c, degrees)]));
    return present(facts);
}

/**
 * The temperature and battery panels. `hardware` is undefined until GetHardware answers,
 * and null if it did not.
 */
export function detailModel(totals, panel, hardware) {
    const battery = totals?.battery;
    let value = DASH;
    if (panel === 'temperature' && totals?.temp_c != null)
        value = degrees(totals.temp_c);
    else if (panel === 'battery' && battery)
        value = `${Math.round(battery.charge_pct)}%${battery.charging ? ', charging' : ''}`;

    const facts = !hardware ? [] : panel === 'battery' ? batteryFacts(hardware, battery?.watts) : temperatureFacts(hardware);
    let empty = null;
    if (hardware === undefined)
        empty = 'Reading…';
    else if (hardware === null)
        empty = 'Could not read the details';
    else if (!facts.length)
        empty = 'Nothing reported';
    return {title: panel === 'battery' ? 'Battery' : 'Temperature', value, facts, empty};
}
