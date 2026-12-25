// Everything with the keyboard alone: reach the button, open the window, open a panel,
// move, Stop, and leave.
import GLib from 'gi://GLib';
import * as h from '../harness.js';

export default function run() {
    const {check, expect, state, popover, pressKey, launches, helper} = h;
    const fake = h.takeOver();
    // Ubuntu's desktop icons window maps late and takes the keyboard when it does.
    h.sleep(GLib.getenv('PERCH_SHELL_MODE') === 'ubuntu' ? 6000 : 0);
    h.away();

    // The shell's own way in: Ctrl+Alt+Tab to the top bar, then arrows.
    // Which group a number of Tabs lands on depends on the session, so more are tried.
    const {key} = h;
    const visited = [];
    for (let tabs = 1; tabs <= 5 && state().focus !== 'indicator'; tabs++) {
        key('Control_L', true);
        key('Alt_L', true);
        for (let i = 0; i < tabs; i++)
            pressKey('Tab');
        h.sleep(300);
        key('Alt_L', false);
        key('Control_L', false);
        h.sleep(600);
        visited.push(state().focus);
        for (let i = 0; i < 12 && state().focus !== 'indicator'; i++) {
            pressKey('Right');
            visited.push(state().focus);
        }
    }
    check('the button is reachable with Ctrl+Alt+Tab and arrows', state().focus === 'indicator', visited);

    pressKey('Down');
    expect('and Down opens a panel from there', () => popover()?.texts.includes('CPU'), 2000);
    pressKey('Escape');
    check('Escape hands the focus back', !popover() && state().focus === 'indicator', state());

    let launched = launches().length;
    pressKey('Return');
    expect('Enter on it opens the window', () => launches().length === launched + 1, 3000);
    helper('FocusIndicator');
    launched = launches().length;

    pressKey('Down');
    expect('Down opens the CPU panel', () => popover()?.texts.includes('CPU') && popover().rows.length > 0, 2000);
    check('with the focus on the card and no grab', state().focus === 'card' && state().modal === 0, state());
    h.popoverShot('keyboard-card');
    const first = popover().rows.find(r => r.button);
    pressKey('Down');
    check('Down reaches the first Stop', state().focus === `Stop ${first.name}`, state().focus);
    pressKey('Down');
    const second = popover().rows.filter(r => r.button)[1];
    check('Down again the next', state().focus === `Stop ${second.name}`, state().focus);
    pressKey('Up');
    check('Up goes back', state().focus === `Stop ${first.name}`, state().focus);
    h.popoverShot('keyboard-focus');

    pressKey('Return', 1500);
    const label = () => popover().rows.find(r => r.name === first.name).button.label;
    check('a held Enter only asks', label() === 'Sure?' && !fake.stops.length, {label: label(), stops: fake.stops});
    h.sleep(600);
    pressKey('Return');
    expect('a second Enter stops', () => fake.stops.length === 1 && label() === 'Stopping…', 3000);
    check('once, with that row\'s ids', fake.stops.length === 1 && fake.stops[0].join() === fake.top.find(a => a.name === first.name).ids.join(), fake.stops);
    pressKey('Down');
    pressKey('space');
    h.sleep(100);
    pressKey('space');
    check('two quick presses of Space do not confirm', fake.stops.length === 1, fake.stops);
    check('the focused row still asks', popover().rows.some(r => r.button?.focused && r.button.label === 'Sure?'), popover().rows);
    check('no window was opened by any of this', launches().length === launched, launches());

    // The pointer does not take over a panel the keyboard holds.
    h.move(...h.hotspot('network'));
    h.sleep(700);
    check('a pointer passing by leaves it', popover().texts.includes('CPU'), popover().texts);
    h.away();
    h.sleep(700);
    check('and leaving does not close it', !!popover(), popover());

    pressKey('Right');
    expect('Right moves to the RAM panel', () => popover()?.texts.includes('Memory'), 2000);
    check('with the focus on its card', state().focus === 'card', state().focus);
    pressKey('Right');
    expect('and to the network', () => popover()?.texts.includes('Network') && popover().rows.some(r => r.button), 2000);
    pressKey('Down');
    check('where Down reaches Stop too', state().focus === popover().rows.find(r => r.button).button.spoken, state().focus);
    pressKey('Right');
    expect('and round to CPU', () => popover()?.texts.includes('CPU'), 2000);
    pressKey('Left');
    expect('Left goes back', () => popover()?.texts.includes('Network'), 2000);
    pressKey('Return');
    expect('Enter on a card opens the window', () => launches().length === launched + 1 && !popover(), 3000);

    helper('FocusIndicator');
    pressKey('Down');
    pressKey('Down');
    pressKey('Escape');
    check('Escape closes and returns to the button', !popover() && state().focus === 'indicator', state());

    pressKey('Down');
    helper('DropFocus');
    expect('the focus going elsewhere closes it', () => !popover(), 2000);
    helper('FocusIndicator');
    pressKey('Down');
    helper('QuickSettings', '(b)', true);
    expect('as does a menu', () => !popover(), 2000);
    helper('QuickSettings', '(b)', false);
    h.sleep(300);

    // Losing the daemon hides the rows while one of them holds the keyboard.
    helper('FocusIndicator');
    pressKey('Down');
    pressKey('Down');
    check('a row is focused', popover().rows.some(r => r.button?.focused), state().focus);
    fake.silent = true;
    expect('when the daemon goes quiet the panel waits', () => popover()?.texts.includes('Waiting for Perch…'), 12000);
    h.sleep(300);
    check('with the focus back on the card', state().focus === 'card', state().focus);
    fake.silent = false;
    expect('and fills again when it returns', () => popover()?.rows.some(r => r.button), 8000);
    pressKey('Escape');

    helper('FocusIndicator');
    pressKey('Down');
    h.disable();
    check('disable with the keyboard in the panel leaves nothing', !state().indicator && !popover() && state().focus === null, state());
    h.enable();
    expect('and it works again', () => h.texts().includes('12%'));
    // Ubuntu restarts its own extensions with ours, and the desktop icons window takes the focus.
    h.sleep(GLib.getenv('PERCH_SHELL_MODE') === 'ubuntu' ? 6000 : 0);
    helper('FocusIndicator');
    pressKey('Down');
    expect('from the keyboard too', () => popover()?.texts.includes('CPU'), 3000);
    pressKey('Escape');
    positions(fake);
}

// A button in each part of the panel: all reachable, and the panel keys cross between them.
function positions(fake) {
    const {check, expect, state, popover, pressKey, key, helper} = h;
    fake.setConfig(c => c.bar.items.forEach(i => Object.assign(i, {
        shown: i.shown || i.kind === 'temperature',
        position: {cpu: 'left', ram: 'left', temperature: 'center'}[i.kind] ?? 'right',
    })));
    helper('DropFocus');

    const reached = new Set();
    const visited = [];
    const note = () => {
        visited.push(state().focus);
        if (state().focusButton)
            reached.add(state().focusButton);
    };
    for (let tabs = 1; tabs <= 5 && reached.size < 3; tabs++) {
        key('Control_L', true);
        key('Alt_L', true);
        for (let i = 0; i < tabs; i++)
            pressKey('Tab');
        h.sleep(300);
        key('Alt_L', false);
        key('Control_L', false);
        h.sleep(600);
        note();
        for (let i = 0; i < 16 && reached.size < 3; i++) {
            pressKey('Right');
            note();
        }
    }
    check('Ctrl+Alt+Tab and arrows reach all three buttons', reached.size === 3, {reached: [...reached], visited});

    helper('FocusButton', '(s)', 'center');
    pressKey('Down');
    expect('Down opens the button\'s own first panel', () => popover()?.texts.includes('Temperature'), 2000);
    pressKey('Right');
    expect('Right crosses to the next position', () => popover()?.texts.includes('Network'), 2000);
    check('with the focus on its card', state().focus === 'card', state().focus);
    pressKey('Right');
    expect('and round to the left', () => popover()?.texts.includes('CPU'), 2000);
    pressKey('Left');
    expect('and Left goes back', () => popover()?.texts.includes('Network'), 2000);
    pressKey('Escape');
    check('Escape returns to the button of the panel it closed', !popover() && state().focusButton === 'right', state().focusButton);
    helper('FocusButton', '(s)', 'left');
    pressKey('Down');
    pressKey('Escape');
    check('whichever that is', !popover() && state().focusButton === 'left', state().focusButton);
}
