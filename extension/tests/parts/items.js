// Temperature, battery and the keep-awake cup, and what the panels ask the daemon for:
// the graph's history, the facts, and the lists that may fail.
import * as h from '../harness.js';

export default function run() {
    const fake = h.takeOver();
    const sample = fake.totals;
    fake.config.bar.items.forEach(i => (i.shown = true));
    fake.setConfig(() => {});
    still(fake, sample);
    readings(fake, sample);
    alone(fake, sample);
    cup(fake, sample);
    graphs(fake, sample);
    facts(fake);
    failures(fake);
}

const icons = () => h.state().indicator.icons.join();
const names = () => (h.popover()?.rows ?? []).map(r => r.name);

// A frame costs the whole panel a repaint, so a reading that changes nothing must not cause one.
function still(fake, sample) {
    const {check, helper, sleep} = h;
    const meters = ['graph', 'ring', 'bar'];
    const styles = fake.config.bar.items.map(i => i.style);
    fake.setConfig(c => c.bar.items.filter(i => ['cpu', 'ram', 'swap'].includes(i.kind))
        .forEach((i, n) => (i.style = meters[n])));
    const send = () => {
        for (let i = 0; i < 10; i++)
            fake.emit(sample);
    };
    // The graphs keep changing until their points are all the same reading.
    send();
    sleep(500);
    const before = helper('Frames')[0];
    send();
    const drawn = helper('Frames')[0] - before;
    // The panel's clock may turn a minute meanwhile.
    check(`ten unchanged readings draw at most one frame (${drawn})`, drawn <= 1);
    fake.setConfig(c => c.bar.items.forEach((i, n) => (i.style = styles[n])));
}

function readings(fake, sample) {
    const {check, texts, state} = h;
    fake.emit({...sample, temp_c: 71.6, battery: {charge_pct: 40, charging: true}});
    check('temperature is rounded degrees', texts().includes('72 °C'), texts());
    check('a charging battery has the charging icon', icons().endsWith('temperature,charging') && texts().includes('40%'), icons());
    check('and says so', state().indicator.name.includes('Battery 40%, charging'), state().indicator.name);
    h.barShot('items-charging');
    fake.emit({...sample, temp_c: null, battery: null});
    check('without readings the two are hidden',
        !texts().some(t => t.includes('°C') || t === '40%') && !icons().includes('temperature') && !icons().includes('charging'), {texts: texts(), icons: icons()});
    check('and have no pill', !state().indicator.hotspots.some(s => s.panel === 'temperature' || s.panel === 'battery'), state().indicator.hotspots);
    fake.emit(sample);
    check('they come back with a reading', texts().includes('52 °C') && texts().includes('85%') && icons().endsWith('temperature,battery'), texts());

    // A button whose only item has no reading takes no room at all.
    fake.setConfig(c => (c.bar.items.find(i => i.kind === 'battery').position = 'left'));
    check('a lone battery on the left', state().buttons.left.visible && state().buttons.left.texts.join() === '85%', state().buttons.left);
    h.hover('battery', 'Battery');
    fake.emit({...sample, battery: null});
    check('loses its button with its reading', !state().buttons.left.visible, state().buttons.left);
    check('and its open panel', !h.popover(), h.popover()?.texts);
    h.away();
    fake.emit(sample);
    check('and gets it back', state().buttons.left.visible, state().buttons.left);
    fake.setConfig(c => (c.bar.items.find(i => i.kind === 'battery').position = 'right'));
}

// Every item that is on has nothing to read: Perch's icon stands in, and opens the window.
function alone(fake, sample) {
    const {check, expect, state, move, away, click, pressKey, helper, launches} = h;
    const none = {...sample, temp_c: null, battery: null};
    check('no icon of Perch\'s own while an item shows', !Object.values(state().buttons).some(b => b.plain), state().buttons);
    fake.setConfig(c => c.bar.items.forEach(i => Object.assign(i, {
        shown: i.kind === 'temperature' || i.kind === 'battery',
        position: i.kind === 'temperature' ? 'left' : 'right',
    })));
    fake.emit(none);
    const shown = () => Object.entries(state().buttons).filter(([, b]) => b.visible);
    check('with no reading at all, one button stays', shown().map(([p]) => p).join() === 'right', state().buttons);
    const [[, button]] = shown();
    check('and it is Perch\'s icon', button.plain && !button.texts.length && !button.hotspots.length && button.w > button.plain.w && button.h > 0, button);
    check('drawn square, not stretched', button.plain.w === button.plain.h, button.plain);
    h.areaShot('items-plain', 1440 - 400, 0, 400, button.h);

    let before = launches().length;
    move(...h.centre(button));
    h.sleep(120);
    click();
    expect('a click on it opens the window', () => launches().length === before + 1, 3000);
    away();
    before = launches().length;
    helper('FocusButton', '(s)', 'right');
    pressKey('Return');
    expect('and Return does', () => launches().length === before + 1, 3000);
    helper('DropFocus');

    fake.emit({...sample, battery: null});
    check('a reading takes its place', !state().indicator.plain && state().buttons.left.visible && !state().buttons.right.visible, state().buttons);
    fake.emit(sample);
    fake.setConfig(c => c.bar.items.forEach(i => Object.assign(i, {shown: true, position: 'right'})));
}

function cup(fake, sample) {
    const {check, state} = h;
    const until = 1_800_000_000;
    const clock = new Date(until * 1000);
    const time = `${String(clock.getHours()).padStart(2, '0')}:${String(clock.getMinutes()).padStart(2, '0')}`;
    check('no cup while the computer may sleep', !state().indicator.cup, state().indicator.cup);
    fake.emit({...sample, awake: {until, screen: false}});
    let {indicator} = state();
    check('a cup while it is kept awake, named with the end', indicator.cup?.name === `Keeping the computer awake until ${time}`, indicator.cup);
    check('the button says it too', indicator.name.endsWith(`, Keeping the computer awake until ${time}`), indicator.name);
    check('drawn square, not stretched', indicator.cup.w === indicator.cup.h, indicator.cup);
    check('at the right end of the button', indicator.cup.x > Math.max(...indicator.hotspots.map(s => s.x + s.w - 8)) &&
        indicator.cup.x + indicator.cup.w <= indicator.x + indicator.w, {cup: indicator.cup, hotspots: indicator.hotspots});
    h.barShot('items-awake');
    fake.emit({...sample, awake: {until: null, screen: true}});
    check('or until it is turned off', state().indicator.cup.name === 'Keeping the computer awake until you turn it off, screen on', state().indicator.cup);

    fake.setConfig(c => c.bar.items.forEach(i => (i.position = i.kind === 'ram' ? 'center' : 'left')));
    const {left, center} = state().buttons;
    check('it follows the rightmost position in use', center.cup && !left.cup, state().buttons);
    h.areaShot('items-awake-center', 0, 0, 1440, center.h);
    fake.setConfig(c => c.bar.items.forEach(i => (i.shown = false)));
    check('with nothing else to show, it stands on the right', state().buttons.right?.cup && !state().buttons.left, state().buttons);
    fake.setConfig(c => c.bar.items.forEach(i => Object.assign(i, {shown: true, position: 'right'})));
    fake.emit(sample);
    indicator = state().indicator;
    check('and it goes when the computer may sleep again', !indicator.cup, indicator.cup);
}

function graphs(fake, sample) {
    const {check, expect, popover, move, leave} = h;
    const line = (value) => Array(120).fill(value);
    Object.assign(fake.history, {
        cpu: [...Array(60).fill(null), ...Array(60).fill(30)],
        disk_read: line(1e6), disk_write: line(2e5),
    });
    fake.emit({...sample, cpu: {...sample.cpu, used: 70}});
    fake.calls.length = 0;
    h.hover('cpu', 'Firefox');
    const graph = () => popover().graph;
    check('the history is asked for when a panel opens', fake.asked('GetHistory').join() === 'GetHistory five-minutes', fake.calls);
    check('and drawn, continued from Totals',
        graph().points[0] === 60 && graph().last[0] === 70 && graph().max > 70, graph());
    check('the graph is small and named', graph().h === 38 && graph().spoken === 'CPU over the last five minutes', graph());
    fake.emit({...sample, cpu: {...sample.cpu, used: 45}});
    check('each reading extends it', graph().last[0] === 45, graph());
    h.sleep(2600);
    fake.emit({...sample, cpu: {...sample.cpu, used: 20}});
    check('by scrolling, as time passes', graph().points[0] > 60 && graph().points[0] <= 62, graph());
    move(...h.hotspot('disk'));
    expect('the next panel opens', () => popover()?.texts.includes('Disk'), 1500);
    check('without asking again', fake.asked('GetHistory').length === 1, fake.calls);
    check('and draws its own two lines', graph().points.join() === '120,120', graph());
    leave();
    h.hover('cpu', 'Firefox');
    check('a panel opened afresh asks again', fake.asked('GetHistory').length === 2, fake.calls);
    leave();

    // A daemon slow to answer GetHistory holds nothing up.
    fake.stalled.add('GetHistory');
    h.hover('cpu', 'Firefox');
    check('the panel opens without the history', names().length > 0 && graph().points[0] === 1, graph());
    leave();
    fake.stalled.clear();
    fake.failing.add('GetHistory');
    h.hover('memory', 'Firefox');
    h.sleep(300);
    check('and without one that fails', names().length > 0 && graph().points[0] === 1 && graph().last[0] === sample.mem_used, graph());
    h.popoverShot('items-no-history');
    leave();
    fake.failing.clear();
    fake.emit(sample);
}

function facts(fake) {
    const {check, popover, leave} = h;
    fake.calls.length = 0;
    h.sleep(2500);
    check('no hardware is asked for while closed', !fake.asked('GetHardware').length, fake.calls);
    fake.hardware.sensors = [
        {label: 'Processor', kind: 'temperature', value: 61.4},
        {label: 'Processor fan', kind: 'fan', value: 3100},
        {label: 'SSD', kind: 'temperature', value: 44},
    ];
    h.hover('temperature', 'Processor');
    h.sleep(2500);
    check('the temperature panel asks once', fake.asked('GetHardware').length === 1 && !fake.asked('GetTopApps').length, fake.calls);
    check('and lists the sensors, then the battery', JSON.stringify(popover().facts) === JSON.stringify([
        ['Processor', '61 °C'], ['SSD', '44 °C'], ['Processor fan', '3100 rpm'], ['Battery', '31 °C'],
    ]), popover().facts);
    check('with the reading from Totals above', popover().texts.slice(0, 2).join() === 'Temperature,52 °C' && !popover().rows.length, popover().texts);
    h.popoverShot('items-temperature');
    leave();

    fake.calls.length = 0;
    h.hover('battery', 'Health');
    check('the battery panel asks as it opens', fake.asked('GetHardware').length === 1, fake.calls);
    check('and says what the battery does', popover().facts.some(f => f.join() === 'Health,89% of new') &&
        popover().facts.some(f => f.join() === 'Time left,About 4 h'), popover().facts);
    check('with its watts as the graph', popover().graph.points[0] === 120, popover().graph);
    fake.emit({...fake.totals, battery: {charge_pct: 85, charging: false, watts: 21}});
    check('which Totals keeps moving', popover().graph.last[0] === 21 && popover().graph.max >= 21, popover().graph);
    check('and the Power line says what the graph ends on', popover().facts.some(f => f.join() === 'Power,21.0 W'), popover().facts);
    h.popoverShot('items-battery');
    leave();

    fake.failing.add('GetHardware');
    h.hover('battery', 'Could not read the details');
    check('a failed GetHardware is said quietly', popover().texts.includes('Could not read the details') && !popover().facts.length, popover().texts);
    h.popoverShot('items-battery-failed');
    leave();
    fake.failing.clear();
}

function failures(fake) {
    const {check, expect, popover, leave} = h;
    for (const [panel, by] of [['network', 'network'], ['disk', 'disk']]) {
        fake.failing.add(`GetTopApps ${by}`);
        h.hover(panel, 'Could not list the apps');
        const p = popover();
        check(`${panel}: a failed list is said quietly`, p.texts.includes('Could not list the apps') && !p.rows.length, p.texts);
        check(`${panel}: the rest of the panel is there`,
            p.graph && (panel !== 'network' || p.texts.includes('Internet health')), p.texts);
        h.popoverShot(`items-${panel}-failed`);
        fake.failing.clear();
        expect(`${panel}: the list fills in when it works`, () => popover()?.rows.length > 0, 3500);
        fake.failing.add(`GetTopApps ${by}`);
        h.sleep(2500);
        check(`${panel}: a later failure keeps the rows`, popover().rows.length > 0, popover().texts);
        fake.failing.clear();
        leave();
    }
}
