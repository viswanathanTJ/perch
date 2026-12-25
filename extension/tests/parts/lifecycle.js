// A daemon that comes, goes and stops answering; disable and enable; the window list.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as h from '../harness.js';

export default function run() {
    const {check, expect, waitFor, sleep, state, texts, popover, move, away} = h;
    const fake = h.fakeDaemon();
    const sample = fake.totals;

    GLib.unlink(`${h.env.root}/data/dbus-1/services/${h.NAME}.service`);
    sleep(300);
    h.stopDaemon();
    expect('with no daemon the bar shows dashes', () => texts().filter(t => t === '—').length === 4);
    h.barShot('bar-no-daemon');

    for (const panel of ['network', 'cpu']) {
        h.hover(panel, 'Waiting for Perch…');
        check(`the ${panel} panel says it is waiting`, popover().texts.includes('Waiting for Perch…'), popover().texts);
        h.popoverShot(`waiting-${panel}`);
        h.leave();
    }

    fake.config.refresh_secs = 1;
    fake.own();
    expect('a daemon that appears is picked up', () => texts().includes('12%'));

    const width = () => state().indicator.w;
    fake.emit({...sample, cpu: {...sample.cpu, used: 5}, net_down: 0, net_up: 0});
    const narrow = width();
    fake.emit({...sample, cpu: {...sample.cpu, used: 64}, net_down: 888e6, net_up: 999e3});
    check('changing numbers do not move the bar', width() === narrow, {narrow, wide: width()});
    h.barShot('bar-wide-values');
    fake.emit(sample);

    // The resend below is timed from an enable made here: how long ago the shell did the first
    // one depends on the load.
    h.disable();
    h.enable();
    expect('enabled afresh', () => texts().includes('12%'));

    const windows = fake.windows;
    windows.length = 0;
    const opener = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
    opener.setenv('WAYLAND_DISPLAY', 'perch-test', true);
    opener.setenv('GDK_BACKEND', 'wayland', true);
    opener.setenv('GTK_A11Y', 'none', true);
    const client = opener.spawnv(['gjs', '-m', `${h.here}/window.js`]);
    const pid = Number(client.get_identifier());
    expect('a new window is reported with its pid', () => windows.at(-1)?.includes(pid));
    client.force_exit();
    expect('and dropped when it closes', () => windows.length > 1 && !windows.at(-1).includes(pid));

    // No window changes and no daemon restart from here on, so only the 60 s timer can send.
    const periodic = () => fake.windowTimes.some(t => Math.abs((t - h.env.enabledAt) / 1e6 - 60) < 2.5);
    expect('the window list is sent again 60 s after enable', periodic, 63000);
    check('and it is the full list', JSON.stringify(windows.at(-1)) === JSON.stringify(windows.at(-2)), windows.slice(-2));

    fake.silent = true;
    expect('a daemon that stops answering turns into dashes', () => texts().includes('—'), 12000);
    fake.silent = false;
    fake.emit(sample);
    expect('and recovers', () => texts().includes('12%'));

    for (const panel of ['network', 'cpu']) {
        h.hover(panel, 'Firefox');
        h.disable();
        const s = state();
        check(`disable with the ${panel} panel open removes everything`, !s.indicator && s.popovers.length === 0 && s.modal === 0, s);
        fake.calls.length = 0;
        fake.emit(sample);
        sleep(2500);
        check('and nothing calls the daemon afterwards', fake.calls.length === 0, fake.calls);
        away();
        windows.length = 0;
        h.enable();
        expect('enable brings the bar back', () => texts().includes('12%'));
        check('with no panel', state().popovers.length === 0);
        expect('and the windows are reported again', () => windows.length > 0);
    }
    // With a pill about to open and a Stop armed.
    h.hover('cpu', 'Firefox');
    move(...h.centre(popover().rows.find(r => r.button).button));
    sleep(150);
    h.click();
    move(...h.hotspot('memory'));
    h.disable();
    sleep(3500);
    check('disable while armed and switching leaves nothing', !state().indicator && !popover(), state());
    h.enable();
    expect('and hover still works', () => texts().includes('12%'));
    h.hover('memory', 'Firefox');
    h.leave();

    // A daemon that never answers keeps the first call pending while the extension is disabled.
    h.disable();
    fake.silent = true;
    fake.calls.length = 0;
    h.enable();
    waitFor('the first call is made', () => fake.asked('GetConfig').length, 3000);
    h.disable();
    const made = fake.calls.length;
    sleep(5500);
    check('disable with a call in flight leaves nothing behind',
        !state().indicator && state().popovers.length === 0 && fake.calls.length === made, {calls: fake.calls, state: state()});
    fake.silent = false;

    fake.disown();
    sleep(300);
    h.enable();
    sleep(1500);
    h.disable();
    check('disable while the daemon is away is clean', !state().indicator && state().popovers.length === 0, state());
    h.enable();
    expect('enabled again with no daemon, it shows dashes', () => texts().includes('—'));
    fake.own();
    expect('and recovers when one appears', () => texts().includes('12%'));

    // A shell that is shutting down takes the buttons while the daemon still talks.
    h.helper('DestroyButtons');
    fake.emit(sample);
    sleep(500);
    check('buttons the shell destroyed are not made again', !state().indicator, state().buttons);
    h.disable();
    h.enable();
    expect('and enable makes them anew', () => texts().includes('12%'));

    if (GLib.getenv('PERCH_SLOW')) {
        h.disable();
        sleep(600);
        fake.calls.length = 0;
        sleep(65000);
        check('65 s after disable the resend timer has sent nothing', fake.calls.length === 0, fake.calls);
    }
}
