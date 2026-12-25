// The network panel, moving between pills, and clicks.
import GLib from 'gi://GLib';
import * as h from '../harness.js';

export default function run() {
    hovering();
    switching();
    clicking();
    health();
}

function hovering() {
    const {check, expect, state, popover, move, away} = h;
    away();
    h.sleep(100);
    // Closing the overview leaves the focus on it in GNOME 51, and on nothing before.
    const focused = state().focus;
    move(...h.hotspot('network'));
    h.sleep(80);
    check('the popover waits before opening', !popover());
    expect('hovering the network meter opens the popover', () => popover()?.texts.includes('Firefox'));
    check('opening takes no grab', state().modal === 0, state().modal);
    check('and no keyboard focus', state().focus === focused, state().focus);
    const p = popover();
    check('popover is under the panel, on screen', p.x >= 0 && p.x + p.w <= 1440 && p.y >= state().indicator.h && p.card.y > p.y, p);
    check('a rounded, nearly opaque card', p.radius === 18 && p.opacity >= 0.95 && p.opacity < 1, {radius: p.radius, opacity: p.opacity});
    for (const text of ['Network', '2.4 MB/s', 'Down 2.1 MB/s', 'Up 310 KB/s', '704 KB/s', '↓ 640 KB/s   ↑ 64 KB/s', 'Internet health', 'Good', '24 ms',
        'Latency (to 1.1.1.1)', 'Direct (wlan0)', 'Home · 82% strong'])
        check(`popover shows "${text}"`, p.texts.includes(text), p.texts);
    check('with Stop beside each app that can be stopped',
        p.rows.length > 1 && p.rows.every(r => r.value && r.split && (r.button?.label === 'Stop' || r.lock)), p.rows);
    h.sleep(200);
    h.popoverShot('popover-network');
    move(p.x + 200, p.y + 150);
    h.sleep(800);
    check('it stays while the pointer is inside', !!popover());
    away();
    expect('leaving closes it', () => !popover(), 2000);

    h.helper('QuickSettings', '(b)', true);
    h.sleep(300);
    move(...h.hotspot('network'));
    h.sleep(900);
    const s = state();
    check('no popover while another panel menu is open', s.popovers.length === 0, s.popovers);
    check('and that menu keeps its grab', s.quickSettingsOpen && s.activeMenuIsQuickSettings && s.modal === 1, s);
    h.helper('QuickSettings', '(b)', false);
    away();
    h.sleep(300);

    h.hover('network', 'Firefox');
    h.helper('QuickSettings', '(b)', true);
    expect('a menu opening over an open popover closes it', () => !popover(), 2000);
    h.helper('QuickSettings', '(b)', false);
    away();
    h.sleep(300);
}

function switching() {
    const {check, expect, state, popover, move} = h;
    const open = () => state().indicator.hotspots.filter(s => s.open).map(s => s.panel);

    h.hover('cpu', 'CPU');
    check('the CPU pill is marked', JSON.stringify(open()) === '["cpu"]', open());
    move(...h.hotspot('memory'));
    expect('moving to RAM switches the panel', () => popover()?.texts.includes('Memory'), 1500);
    check('to one panel, under its pill', state().popovers.length === 1 && JSON.stringify(open()) === '["memory"]', open());
    move(...h.hotspot('network'));
    expect('and on to the network', () => popover()?.texts.includes('Network'), 1500);
    move(...h.hotspot('cpu'));
    expect('and back', () => popover()?.texts.includes('CPU'), 1500);
    h.leave();

    // A quick pass over the items opens only the one the pointer rests on.
    h.sleep(200);
    for (const panel of ['cpu', 'memory', 'network', 'memory']) {
        move(...h.hotspot(panel));
        h.sleep(40);
    }
    check('nothing opens during a quick pass', !popover(), popover()?.texts);
    expect('the item rested on opens', () => popover()?.texts.includes('Memory'), 1500);
    check('and only it', state().popovers.length === 1, state().popovers.length);
    for (const panel of ['cpu', 'network', 'cpu', 'memory']) {
        move(...h.hotspot(panel));
        h.sleep(40);
    }
    h.sleep(600);
    check('a quick pass with a panel open ends where it started', popover()?.texts.includes('Memory'), popover()?.texts);
    h.leave();
}

function clicking() {
    const {check, expect, popover, move, away, launches} = h;
    const before = launches().length;
    move(...h.centre(h.state().indicator));
    h.click();
    expect('a click starts `perch` when there is no desktop file', () => launches().length === before + 1, 3000);

    h.hover('network', 'Firefox');
    h.click();
    expect('a click on the network meter launches and closes the popover',
        () => launches().length === before + 2 && !popover(), 3000);
    h.sleep(900);
    check('it stays closed while the pointer rests there', !popover() && launches().length === before + 2);

    h.hover('network', 'Firefox');
    let p = popover();
    move(p.x + 200, p.y + 100);
    h.sleep(100);
    h.click();
    expect('a click in the popover launches and closes it', () => launches().length === before + 3 && !popover(), 3000);

    h.hover('cpu', 'Firefox');
    p = popover();
    move(p.x + 60, p.y + 30);
    h.sleep(100);
    h.click();
    expect('and in the CPU panel', () => launches().length === before + 4 && !popover(), 3000);

    away();
    h.helper('FocusIndicator');
    h.pressKey('Return');
    expect('Return on the focused button launches', () => launches().length === before + 5, 3000);
    h.helper('DropFocus');

    GLib.file_set_contents(`${h.env.root}/data/applications/org.perch.Perch.desktop`,
        `[Desktop Entry]\nType=Application\nName=Perch\nExec=${h.env.root}/bin/perch desktop\n`);
    // The shell re-reads desktop files a few seconds after they change.
    move(...h.centre(h.state().indicator));
    expect('with a desktop file the click goes through it', () => {
        if (launches().includes('desktop'))
            return true;
        h.click();
        h.sleep(900);
        return false;
    }, 12000);
    away();
    h.sleep(200);
}

// What the network panel says when things go wrong, and how many apps it lists.
function health() {
    const {check, popover, texts} = h;
    const fake = h.takeOver();
    const poor = {
        grade: 'poor', latency_ms: 240, jitter_ms: 35, loss_pct: 4.5, dns_ms: null,
        route: {interface: 'tun0', vpn: true}, wifi: null,
    };
    fake.top = ['Google Chrome', 'Microsoft Teams', 'apt', 'A very long application name that will not fit', 'ZapZap', 'curl',
        'seventh', 'eighth', 'ninth'].map((name, i) => ({name, protected: name === 'apt' ? 'installs software' : null,
        cpu: 1, memory: 1, disk: 0, down: 1.8e6 / (i + 1) ** 3, up: 96e3 / (i + 1), ids: [`${900 + i}:1`]}));
    const sample = fake.totals;
    fake.calls.length = 0;
    fake.emit({...sample, health: poor});
    h.sleep(2500);
    check('per-app traffic is not asked for while closed', !fake.asked('GetTopApps').length, fake.calls);
    h.barShot('bar-health-poor');
    h.hover('network', 'Google Chrome');
    for (let i = 0; i < 4; i++) {
        fake.emit();
        h.sleep(800);
    }
    const asked = fake.asked('GetTopApps network 8').length;
    check('it is asked for every 2 s while open', asked >= 2 && asked <= 4, asked);
    check('and no other list with it', fake.asked('GetTopApps').length === asked, fake.calls);
    let p = popover();
    check('popover shows Poor, VPN, loss and eight of nine apps',
        ['Poor', '240 ms', 'Via VPN (tun0)', '4.5%', 'eighth'].every(t => p.texts.includes(t)) && !p.texts.includes('ninth'), p.texts);
    h.popoverShot('popover-poor');
    fake.emit({...sample, health: {...poor, grade: 'fair', latency_ms: 120, wifi: {ssid: 'Cafe', signal_pct: 30}}});
    h.popoverShot('popover-fair');
    fake.setConfig(c => (c.bar.top_apps = 3));
    p = popover();
    check('top_apps sets the rows of the network list', p.texts.includes('apt') && !p.texts.includes('ZapZap') && !p.texts.some(t => t.startsWith('A very')), p.texts);
    h.leave();
    fake.calls.length = 0;
    for (let i = 0; i < 3; i++) {
        fake.emit();
        h.sleep(800);
    }
    check('polling stops when it closes', !fake.asked('GetTopApps').length, fake.calls);
    check('the bar is unharmed', texts().includes('12%'), texts());
}
