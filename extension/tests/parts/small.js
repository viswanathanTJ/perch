// Twenty rows on a 1024x600 screen: the card stays inside it and the list scrolls.
import * as h from '../harness.js';

export default function run() {
    const {check, expect, popover} = h;
    const fake = h.takeOver();
    const names = Array.from({length: 24}, (_, i) => `App ${String(i + 1).padStart(2, '0')}`);
    fake.top = names.map((name, i) => ({name, protected: i % 7 === 3 ? 'system' : null, cpu: 24 - i, memory: (2400 - 10 * i) * 2 ** 20, disk: 1e5 / (i + 1), down: 1e6 / (i + 1), up: 1e4, ids: [`${i + 10}:1`]}));
    fake.setConfig(c => (c.bar.top_apps = 20));

    for (const [panel, expected, file] of [['cpu', 'App 01', 'cpu'], ['memory', 'App 01', 'memory'], ['network', 'App 01', 'network']]) {
        h.hover(panel, expected);
        h.sleep(200);
        const p = popover();
        check(`${panel}: 20 rows`, p.texts.includes('App 20') && !p.texts.includes('App 21'), p.texts.length);
        check(`${panel}: the card is inside the screen`, p.y + p.h <= 600 && p.x >= 0 && p.x + p.w <= 1024, {x: p.x, y: p.y, w: p.w, h: p.h});
        check(`${panel}: the list is cut to what fits`, p.list.shown < p.list.full && p.list.shown > 150, p.list);
        h.areaShot(`small-${file}`, 0, 0, 1024, 600);
        h.leave();
    }

    h.helper('FocusIndicator');
    h.pressKey('Down');
    expect('the panel opens from the keyboard', () => popover()?.texts.includes('App 01'), 3000);
    // Seventeen of the twenty rows have a button, and the card comes before them.
    for (let i = 0; i < 16; i++)
        h.pressKey('Down');
    h.sleep(500);
    const p = popover();
    check('keyboard focus scrolls the list to its row', p.list.at > 0 && p.rows.some(r => r.button?.focused && r.button.y + r.button.h <= 600), {list: p.list, focused: p.rows.filter(r => r.button?.focused)});
    h.areaShot('small-scrolled', 0, 0, 1024, 600);
    h.pressKey('Escape');
    h.pressKey('Down');
    h.pressKey('Left');
    expect('the network panel too', () => popover()?.texts.includes('Network'), 3000);
    for (let i = 0; i < 16; i++)
        h.pressKey('Down');
    h.sleep(500);
    check('where the list scrolls to the focus too', popover().list.at > 0, popover().list);
    h.pressKey('Escape');
    check('Escape closes it', !popover(), popover()?.texts);
}
