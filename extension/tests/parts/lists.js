// The CPU, RAM, disk and network panels, and Stop. One row is a real `sleep` this test started, so that a
// Stop can really end a process; the stand-in daemon signals nothing else.
import Gio from 'gi://Gio';
import * as h from '../harness.js';

const MB = 2 ** 20;
const app = (name, pid, cpu, memory, over = {}) =>
    ({name, protected: null, cpu, memory, disk: pid * 10, down: pid * 100, up: pid, ids: [`${pid}:1`, `${pid + 1}:1`], ...over});

export default function run() {
    mockLists();
    const fake = h.takeOver();
    const sleeper = Gio.Subprocess.new(['sleep', '600'], Gio.SubprocessFlags.NONE);
    try {
        const pid = Number(sleeper.get_identifier());
        let alive = true;
        sleeper.wait_async(null, () => (alive = false));
        fake.top = [
            app('Editor', 100, 9, 900 * MB),
            app('Browser', 200, 7, 2400 * MB),
            app('sleep', pid, 5, 800 * MB, {ids: [`${pid}:1`], disk: 9e6, down: 9e6, up: 0}),
            app('GNOME Shell', 300, 3, 500 * MB, {protected: 'runs your desktop'}),
            app('Chat', 400, 2, 400 * MB),
            app('A very long application name that will not fit', 500, 1, 300 * MB),
            ...['Six', 'Seven', 'Eight', 'Nine', 'Ten'].map((name, i) => app(name, 600 + 10 * i, 0.9 - i / 10, (200 - 10 * i) * MB)),
        ];
        // Only ever the process started here.
        fake.onStop = ids => {
            if (ids.length === 1 && ids[0] === `${pid}:1`)
                sleeper.send_signal(15);
            return JSON.stringify(ids.map(id => ({id, outcome: 'signalled'})));
        };
        content(fake);
        confirming(fake);
        outcomes(fake);
        stopping(fake, `${pid}:1`, () => alive);
        unconfirmed(fake);
        others(fake);
    } finally {
        sleeper.force_exit();
    }
}

const rows = () => h.popover()?.rows ?? [];
const names = () => rows().map(r => r.name);
const row = name => rows().find(r => r.name === name);

/** Puts the pointer on the Stop button of `name` and clicks it. */
function press(name) {
    h.move(...h.centre(row(name).button));
    h.sleep(120);
    h.click();
    h.sleep(120);
}

function mockLists() {
    const {check, popover} = h;
    h.hover('cpu', 'Firefox');
    const p = popover();
    check('the CPU panel lists the mock apps by CPU',
        p.texts.includes('CPU') && p.texts.includes('12%') && p.rows[0]?.name === 'Firefox' && /^\d+\.\d%$/.test(p.rows[0].value), p);
    h.popoverShot('popover-cpu-mock');
    const stoppable = p.rows.find(r => r.button);
    press(stoppable.name);
    check('a first press asks', row(stoppable.name).button.label === 'Sure?', row(stoppable.name));
    h.sleep(600);
    press(stoppable.name);
    check('the mock accepts the second', row(stoppable.name).button.label === 'Stopping…', row(stoppable.name));
    h.leave();
    h.hover('memory', 'Firefox');
    check('the RAM panel totals memory', popover().texts.includes('Memory') && popover().texts.includes('8.0 GB of 14.0 GB'), popover().texts);
    h.popoverShot('popover-memory-mock');
    h.leave();
}

function content(fake) {
    const {check, expect, popover, state} = h;
    fake.calls.length = 0;
    h.sleep(2500);
    check('no top list is asked for while closed', !fake.asked('GetTopApps').length, fake.calls);

    h.hover('cpu', 'Editor');
    check('it asks for 8 apps by CPU', fake.asked('GetTopApps')[0] === 'GetTopApps cpu 8', fake.calls);
    check('eight rows, busiest first', rows().length === 8 && names().slice(0, 3).join() === 'Editor,Browser,sleep', names());
    check('CPU values', row('Editor').value === '9.0%', row('Editor'));
    check('each stoppable row has a Stop button',
        rows().every(r => r.name === 'GNOME Shell' || r.button?.label === 'Stop'), rows());
    const shell = row('GNOME Shell');
    check('a protected row has none, and says why',
        shell.button === null && shell.lock === 'GNOME Shell cannot be stopped: runs your desktop', shell);
    check('the card is on screen', popover().x >= 0 && popover().x + popover().w <= 1440, popover());
    h.popoverShot('popover-cpu');
    fake.calls.length = 0;
    fake.top[0].cpu = 9.5;
    expect('it refreshes while open', () => row('Editor').value === '9.5%', 3500);
    check('by asking again', fake.asked('GetTopApps cpu').length >= 1 && fake.asked('GetTopApps').length === fake.asked('GetTopApps cpu').length, fake.calls);
    fake.top[0].cpu = 9;
    h.leave();

    fake.calls.length = 0;
    h.hover('memory', 'Browser');
    check('it asks for 8 apps by memory', fake.asked('GetTopApps')[0] === 'GetTopApps memory 8', fake.calls);
    check('largest first, in bytes', names()[0] === 'Browser' && row('Browser').value === '2.3 GB' && row('Chat').value === '400 MB', rows());
    h.popoverShot('popover-memory');
    h.leave();
    fake.calls.length = 0;
    h.sleep(2500);
    check('and stops asking when closed', !fake.asked('GetTopApps').length, fake.calls);

    fake.setConfig(c => (c.bar.top_apps = 3));
    h.hover('cpu', 'Editor');
    check('top_apps sets the rows', rows().length === 3 && fake.asked('GetTopApps').at(-1) === 'GetTopApps cpu 3', rows());
    h.leave();
    fake.setConfig(c => (c.bar.top_apps = 8));
    check('nothing has been stopped yet', fake.stops.length === 0 && state().modal === 0, fake.stops);
}

function confirming(fake) {
    const {check, expect, popover, launches} = h;
    const launched = launches().length;
    h.hover('cpu', 'Editor');
    const before = names().join();
    const ids = fake.top[0].ids.join();
    const focused = h.state().focus;

    press('Editor');
    check('the first press asks "Sure?"', row('Editor').button.label === 'Sure?' && !fake.stops.length, row('Editor'));
    check('a click takes no keyboard focus from the window', h.state().focus === focused && h.state().modal === 0, h.state().focus);
    check('and is spoken', row('Editor').button.spoken === 'Press again to stop Editor', row('Editor').button);
    press('Editor');
    check('a double click does not confirm', row('Editor').button.label === 'Sure?' && !fake.stops.length, fake.stops);

    // The list changes under the armed row: other order, another member. The next refresh
    // brings it, well inside the 3 s.
    fake.top[1].cpu = 50;
    fake.top[0].ids = [fake.top[0].ids[0], '999:1'];
    h.waitFor('the list refreshes', () => row('Browser').value === '50.0%', 2500);
    check('rows hold their order while armed', names().join() === before, {before, now: names()});
    press('Editor');
    check('the second press stops exactly the ids of the first', fake.stops.length === 1 && fake.stops[0].join() === ids, {sent: fake.stops, ids});
    check('the row says it is stopping', row('Editor').button.label === 'Stopping…', row('Editor'));
    check('a press on Stop opens no window and keeps the panel', launches().length === launched && !!popover(), launches());
    press('Editor');
    check('and a press while stopping sends nothing', fake.stops.length === 1, fake.stops);
    fake.top = fake.top.filter(a => a.name !== 'Editor');
    expect('once gone the row says so', () => row('Editor')?.button.label === 'Stopped', 3500);
    check('and stays put under the pointer', names()[0] === 'Editor', names());
    h.move(popover().x + 100, popover().y + 30);
    expect('and leaves when the pointer is off the buttons', () => !row('Editor') && names()[0] === 'Browser', 3500);
    fake.top.unshift(app('Editor', 100, 9, 900 * MB));
    fake.top[2].cpu = 7;
    h.leave();

    fake.stops.length = 0;
    h.hover('cpu', 'Editor');
    press('Editor');
    h.sleep(2000);
    check('it is still armed after 2 s', row('Editor').button.label === 'Sure?', row('Editor'));
    h.sleep(1300);
    check('and no longer after 3 s', row('Editor').button.label === 'Stop', row('Editor'));
    press('Editor');
    check('a late press only arms again', row('Editor').button.label === 'Sure?' && !fake.stops.length, fake.stops);
    press('Chat');
    check('one armed row at a time',
        row('Chat').button.label === 'Sure?' && row('Editor').button.label === 'Stop' && !fake.stops.length, rows());
    h.move(popover().x + 100, popover().y + 30);
    h.sleep(200);
    check('moving within the panel keeps it armed', row('Chat').button.label === 'Sure?', row('Chat'));
    h.away();
    h.sleep(100);
    h.move(popover().x + 100, popover().y + 30);
    h.sleep(200);
    check('leaving the panel disarms', row('Chat')?.button.label === 'Stop', popover()?.rows);
    h.leave();
    check('nothing was stopped', !fake.stops.length, fake.stops);
}

function outcomes(fake) {
    const {check, expect} = h;
    const confirm = name => {
        press(name);
        h.sleep(550);
        press(name);
    };
    const answer = fake.onStop;
    const reply = outcome => ids => JSON.stringify(ids.map(id => ({id, outcome})));
    h.hover('cpu', 'Editor');
    for (const [outcome, label] of [['failed', 'Failed'], ['protected', 'Protected']]) {
        fake.onStop = reply(outcome);
        confirm('Editor');
        expect(`a ${outcome} answer shows "${label}"`, () => row('Editor').button.label === label, 2000);
        expect('which clears by itself', () => row('Editor').button.label === 'Stop', 7000);
    }
    fake.onStop = () => {
        throw new Error('no');
    };
    confirm('Chat');
    expect('an error from the daemon shows "Failed"', () => row('Chat').button.label === 'Failed', 2000);
    h.popoverShot('popover-cpu-failed');
    // Signalled, but it stays in the list.
    fake.onStop = reply('signalled');
    confirm('Browser');
    check('stopping', row('Browser').button.label === 'Stopping…', row('Browser'));
    expect('a process that will not leave is reported', () => row('Browser').button.label === 'Failed', 11000);
    fake.onStop = answer;
    check('the list is still there', names().length === 8, names());
    h.leave();
}

function stopping(fake, id, alive) {
    const {check, expect} = h;
    fake.stops.length = 0;
    h.hover('memory', 'sleep');
    press('sleep');
    check('a real process survives the first press', alive(), fake.stops);
    h.sleep(550);
    press('sleep');
    expect('and is ended by the second', () => !alive(), 3000);
    check('with its id alone', fake.stops.length === 1 && fake.stops[0].join() === id, fake.stops);
    fake.top = fake.top.filter(a => a.name !== 'sleep');
    expect('its row says Stopped', () => row('sleep')?.button.label === 'Stopped', 3500);
    h.leave();
}

function unconfirmed(fake) {
    const {check, launches} = h;
    fake.setConfig(c => (c.confirm_stop = false));
    fake.stops.length = 0;
    const launched = launches().length;
    h.hover('cpu', 'Chat');
    const ids = row('Chat') && fake.top.find(a => a.name === 'Chat').ids.join();
    press('Chat');
    check('with confirm_stop off one press stops', fake.stops.length === 1 && fake.stops[0].join() === ids, fake.stops);
    check('and opens no window', launches().length === launched, launches());
    h.leave();
    fake.setConfig(c => (c.confirm_stop = true));
}

// The disk and network lists have the same Stop.
function others(fake) {
    const {check, popover} = h;
    fake.setConfig(c => (c.bar.items.find(i => i.kind === 'disk').shown = true));
    for (const [panel, title, value, split, target, ids] of [
        ['disk', 'Disk', '2 KB/s', undefined, 'Browser', '200:1,201:1'],
        ['network', 'Network', '20.2 KB/s', '↓ 20 KB/s   ↑ 0.2 KB/s', 'Editor', '100:1,101:1'],
    ]) {
        fake.top = [app('Editor', 100, 9, MB), app('Browser', 200, 7, MB), app('GNOME Shell', 300, 3, MB, {protected: 'runs your desktop'})];
        fake.stops.length = 0;
        fake.calls.length = 0;
        h.hover(panel, 'Editor');
        check(`${panel}: it asks for 8 apps`, fake.asked('GetTopApps')[0] === `GetTopApps ${panel} 8`, fake.calls);
        check(`${panel}: busiest first`, names().join() === 'GNOME Shell,Browser,Editor' && popover().texts.includes(title), names());
        check(`${panel}: with its own numbers`, row('Browser').value === value && row('Browser').split?.text === split, row('Browser'));
        check(`${panel}: a protected app has a lock`, row('GNOME Shell').button === null && !!row('GNOME Shell').lock, row('GNOME Shell'));
        press(target);
        check(`${panel}: Stop asks first`, row(target).button.label === 'Sure?' && !fake.stops.length, row(target));
        h.sleep(550);
        press(target);
        check(`${panel}: and then sends that app's ids`, fake.stops.length === 1 && fake.stops[0].join() === ids, fake.stops);
        h.popoverShot(`popover-${panel}-stopping`);
        h.leave();
    }
}
