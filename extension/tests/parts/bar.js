// The top bar itself: every style, plain numbers, and where each item sits.
import * as h from '../harness.js';

export default function run() {
    const {check, expect, state, texts} = h;
    expect('the bar shows the daemon numbers', () => ['12%', '57%', '2.1 MB/s', '310 KB/s'].every(t => texts().includes(t)));
    check('the button is named for screen readers',
        state().indicator.name === 'System monitor: CPU 12%, RAM 57%, internet health good, download 2.1 MB/s, upload 310 KB/s', state().indicator.name);
    check('one button, for the one position in use', Object.keys(state().buttons).join() === 'right', state().buttons);
    // Ubuntu's own indicators may land in front of it.
    check('it starts in the right box, before the system menu',
        state().indicator.box === 'right' && state().indicator.index < state().indicator.siblings - 1, state().indicator);
    h.barShot('bar-default');

    const defaults = JSON.parse(h.daemon('GetConfig')[0]);
    const layout = (name, change, settle = 0) => {
        h.setConfig(c => {
            Object.assign(c, JSON.parse(JSON.stringify(defaults)), {refresh_secs: 1});
            change(c);
        });
        h.sleep(settle);
        h.barShot(`bar-${name}`);
    };
    const style = (c, value) => c.bar.items.forEach(i => Object.assign(i, {style: value, name: false}));
    const show = (c, ...kinds) => c.bar.items.forEach(i => (i.shown = kinds.includes(i.kind)));
    const entry = (c, kind) => c.bar.items.find(i => i.kind === kind);
    const same = list => JSON.stringify(texts()) === JSON.stringify(list);
    const icons = () => state().indicator.icons.join();

    layout('rings-percent', c => style(c, 'ring-percent'));
    check('names can be hidden', !texts().includes('CPU') && texts().includes('12%'), texts());
    layout('rings-only', c => style(c, 'ring'));
    check('rings carry no numbers', !texts().includes('12%'), texts());
    layout('bars', c => style(c, 'bar'));
    layout('graphs', c => {
        style(c, 'graph');
        show(c, 'cpu', 'ram', 'swap', 'disk', 'network');
    }, 7500);
    layout('names-hidden', c => style(c, 'label'));
    layout('with-disk', c => c.bar.items.forEach(i => (i.shown = true)));
    check('the disk is its percentage', ['DISK', '61%'].every(t => texts().includes(t)) && !texts().includes('1.2 MB/s'), texts());
    check('temperature and battery read what Totals says', ['52 °C', '85%'].every(t => texts().includes(t)), texts());
    check('with their icons and no words', icons() === 'temperature,battery' && !texts().includes('TEMP'), {icons: icons(), texts: texts()});

    layout('icons-and-names', c => c.bar.items.forEach(i => Object.assign(i, {shown: true, icon: true, name: true})));
    check('icon and name together', icons() === 'cpu,ram,disk,temperature,battery' && ['CPU', 'RAM', 'DISK', 'TEMP', 'BAT'].every(t => texts().includes(t)), {icons: icons(), texts: texts()});
    layout('icons-only', c => c.bar.items.forEach(i => Object.assign(i, {shown: true, icon: true, name: false})));
    check('icons without names', icons() === 'cpu,ram,disk,temperature,battery' && !texts().includes('CPU') && state().indicator.arrows === 2, {icons: icons(), texts: texts()});
    layout('names-only', c => c.bar.items.forEach(i => Object.assign(i, {shown: true, icon: false, name: true})));
    check('names without icons, and no arrows', icons() === '' && state().indicator.arrows === 0 && texts().includes('BAT'), state().indicator);

    layout('plain', c => {
        c.bar.items.forEach(i => Object.assign(i, {icon: false, name: false}));
        show(c, 'cpu', 'ram', 'network');
    });
    check('plain numbers: no words, no icons', same(['12%', '57%', '2.1 MB/s', '310 KB/s']), texts());
    check('and nothing is drawn', state().indicator.drawings === 0, state().indicator);
    layout('one-line', c => (c.network.two_lines = false));
    check('arrows on one line', state().indicator.arrows === 2, state().indicator);
    layout('one-line-no-arrows', c => {
        c.network.two_lines = false;
        entry(c, 'network').icon = false;
    });
    check('arrows can be turned off', state().indicator.arrows === 0 && texts().includes('2.1 MB/s'), state().indicator);

    layout('minimal', c => {
        style(c, 'ring');
        entry(c, 'ram').style = 'ring-percent';
        show(c, 'ram', 'ring');
    });
    layout('short-2-decimals', c => Object.assign(c.network, {unit: 'short', decimals: 2}));
    check('short units', texts().includes('2.1 M/s'), texts());
    layout('bits-0-decimals', c => Object.assign(c.network, {unit: 'bits', decimals: 0}));
    check('bit units', texts().includes('17 Mb/s') && texts().includes('2 Mb/s'), texts());
    layout('warning', c => {
        c.bar.swap_above = 10;
        c.limits.cpu = {amber: 10, red: 95};
        c.limits.ram = {amber: 50, red: 90};
        c.limits.swap = {amber: 10, red: 80};
        c.limits.latency_ms = {amber: 20, red: 200};
        c.ring = 'latency';
    });
    check('swap appears above its threshold', texts().includes('SWAP') && texts().includes('18%'), texts());
    layout('critical', c => {
        c.bar.swap_above = 10;
        for (const kind of ['cpu', 'ram', 'swap'])
            c.limits[kind] = {amber: 1, red: 10};
        c.limits.latency_ms = {amber: 10, red: 20};
        c.ring = 'latency';
    });
    layout('ring-bandwidth', c => (c.ring = 'bandwidth'));
    layout('ring-wifi', c => (c.ring = 'wifi'));
    layout('nothing', c => show(c));
    check('with every item off the button is Perch\'s icon', state().indicator?.visible && state().indicator.plain && !texts().length, state().indicator);
    layout('default-again', () => {});

    positions();
}

// CPU and RAM on the left, temperature in the centre, the rest where they were.
const SPREAD = {cpu: 'left', ram: 'left', temperature: 'center'};

function spread(c) {
    c.bar.items.forEach(i => Object.assign(i, {
        shown: i.shown || i.kind === 'temperature' || i.kind === 'battery',
        position: SPREAD[i.kind] ?? 'right',
    }));
}

function positions() {
    const {check, expect, state, popover, move} = h;
    const layoutOf = () => Object.fromEntries(Object.entries(state().buttons).map(([p, b]) => [p, b.texts.join(' ')]));
    const before = state().buttons.right;

    h.setConfig(spread);
    h.sleep(300);
    const {left, center, right} = state().buttons;
    check('one button per position in use', Object.keys(state().buttons).join() === 'left,center,right', state().buttons);
    check('each in its own part of the panel', left.box === 'left' && center.box === 'center' && right.box === 'right', state().buttons);
    check('left and centre after what was there', left.index === left.siblings - 1 && center.index === center.siblings - 1 && right.index < right.siblings - 1, state().buttons);
    check('with its own items', JSON.stringify(layoutOf()) === JSON.stringify({
        left: 'CPU 12% RAM 57%', center: '52 °C', right: '2.1 MB/s 310 KB/s 85%',
    }), layoutOf());
    check('and its own name', left.name === 'System monitor: CPU 12%, RAM 57%' && center.name === 'System monitor: Temperature 52 °C', [left.name, center.name]);
    check('the button on the right was kept', right.id === before.id, [before.id, right.id]);
    h.areaShot('panel-three', 0, 0, 1440, right.h);

    for (const [panel, title] of [['cpu', 'CPU'], ['temperature', 'Temperature'], ['battery', 'Battery']]) {
        h.hover(panel, title);
        const p = popover();
        const [x] = h.hotspot(panel);
        check(`${panel}: its panel opens under its pill, on screen`,
            p.x >= 0 && p.x + p.w <= 1440 && p.card.x <= x && p.card.x + p.card.w >= x, {card: p.card, x});
        h.popoverShot(`positions-${panel}`);
        h.leave();
    }
    const open = () => state().indicator.hotspots.filter(s => s.open).map(s => s.panel);
    h.hover('cpu', 'CPU');
    move(...h.hotspot('temperature'));
    expect('moving to the centre switches the panel', () => popover()?.texts.includes('Temperature'), 1500);
    check('to one panel, and marks its pill alone', state().popovers.length === 1 && open().join() === 'temperature', open());
    move(...h.hotspot('network'));
    expect('and on to the right', () => popover()?.texts.includes('Network'), 1500);
    move(...h.hotspot('cpu'));
    expect('and back to the left', () => popover()?.texts.includes('CPU'), 1500);
    check('with one pill marked', open().join() === 'cpu', open());

    h.hover('temperature', 'Temperature');
    h.setConfig(c => (c.bar.items.find(i => i.kind === 'temperature').position = 'right'));
    check('moving an item closes an open panel', !popover(), popover()?.texts);
    h.away();
    const ids = () => Object.values(state().buttons).map(b => b.id);
    // Back and forth, which makes a button, drops it and makes it again.
    for (const position of ['left', 'center', 'right', 'left', 'right', 'center']) {
        h.setConfig(c => c.bar.items.forEach(i => (i.position = position)));
        const {buttons} = state();
        check(`everything to the ${position}: that button alone`,
            Object.keys(buttons).join() === position && buttons[position].box === position, buttons);
    }
    h.setConfig(spread);
    check('and apart again', ids().length === 3, state().buttons);

    const counts = () => Object.values(state().buttons).map(b => b.siblings).join();
    const panel = counts();
    check('enable() a second time does not throw', h.helper('EnableAgain')[0] === '');
    expect('and leaves the same buttons', () => ids().length === 3 && counts() === panel && h.texts().includes('12%'));
    check('and hover still works', (h.hover('memory', 'Memory'), !!popover()));
    h.leave();

    h.disable();
    check('disable removes every button', !state().indicator, state().buttons);
    h.enable();
    expect('enable puts each back where the config says', () => ids().length === 3 && counts() === panel && h.texts().includes('52 °C'));
    h.disable();
    h.enable();
    expect('again, with one of each', () => ids().length === 3 && counts() === panel && state().popovers.length === 0);
}
