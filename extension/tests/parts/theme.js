// The panels follow the config and, on `system`, the desktop's colour scheme, live.
import * as h from '../harness.js';

export default function run() {
    const {check, expect, popover, state, helper} = h;
    const scheme = name => {
        helper('ColorScheme', '(s)', name);
        h.sleep(700);
    };
    const theme = () => popover()?.classes.find(c => c === 'perch2-light' || c === 'perch2-dark');
    // Dark text on a light card, or the other way round.
    const bright = hex => parseInt(hex.slice(1, 3), 16) + parseInt(hex.slice(3, 5), 16) + parseInt(hex.slice(5, 7), 16) > 3 * 128;
    const looks = name => {
        const p = popover();
        return theme() === `perch2-${name}` && bright(p.background) === (name === 'light') && bright(p.foreground) === (name === 'dark');
    };
    h.setConfig(c => c.bar.items.forEach(i => (i.shown = true)));
    const shots = name => {
        for (const [panel, expected] of [['cpu', 'Firefox'], ['memory', 'Firefox'], ['disk', 'Firefox'], ['network', 'Firefox'],
            ['temperature', 'Processor'], ['battery', 'Health']]) {
            h.hover(panel, expected);
            h.popoverShot(`theme-${name}-${panel}`);
            h.leave();
        }
        h.hover('cpu', 'Firefox');
        const button = popover().rows.find(r => r.button).button;
        h.move(...h.centre(button));
        h.sleep(150);
        h.click();
        h.sleep(200);
        h.popoverShot(`theme-${name}-sure`);
        h.leave();
        h.barShot(`theme-${name}-bar`);
    };

    scheme('default');
    h.hover('cpu', 'Firefox');
    check('the desktop\'s Light gives a light panel', looks('light'), popover());
    h.leave();
    shots('light');

    scheme('prefer-dark');
    h.hover('cpu', 'Firefox');
    check('its Dark a dark one', looks('dark'), popover());
    scheme('default');
    check('following the change live', looks('light'), popover());
    scheme('prefer-dark');
    check('and back', looks('dark'), popover());
    h.leave();
    shots('dark');

    h.setConfig(c => (c.theme = 'light'));
    h.hover('network', 'Firefox');
    check('theme = light holds on a dark desktop', looks('light'), popover());
    h.setConfig(c => (c.theme = 'dark'));
    check('theme = dark applies to the open panel', looks('dark'), popover());
    scheme('default');
    check('and holds on a light desktop', looks('dark'), popover());
    h.leave();
    h.setConfig(c => (c.theme = 'system'));

    // Where the shell draws a light top bar, the bar's text turns dark with it.
    scheme('prefer-light');
    h.sleep(1500);
    const bar = state().indicator.foreground;
    print(`note: with prefer-light the bar text is ${bar}`);
    h.setConfig(c => {
        c.limits.cpu = {amber: 10, red: 95};
        c.ring = 'latency';
        c.limits.latency_ms = {amber: 20, red: 200};
    });
    h.barShot('theme-prefer-light-bar');
    h.hover('cpu', 'Firefox');
    check('prefer-light is light', looks('light'), popover());
    h.popoverShot('theme-prefer-light-cpu');
    h.leave();
    scheme('default');

    h.disable();
    scheme('prefer-dark');
    scheme('default');
    check('a scheme change after disable touches nothing', !state().indicator && !popover(), state());
    h.enable();
    expect('enabled again', () => h.texts().includes('12%'));
}
