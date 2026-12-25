// Run with: gjs -m extension/tests/windows.test.js
// The reporter only needs `global.display` and the window list, so a stand-in for both will do.
import GLib from 'gi://GLib';
import System from 'system';
import {WindowReporter} from '../perch@perch.org/lib/windows.js';

const meta = pid => ({get_pid: () => pid, connectObject() {}, disconnectObject() {}});
globalThis.global = {
    display: {connectObject() {}, disconnectObject() {}},
    get_window_actors: () => [30, 10, 30, -1].map(pid => ({meta_window: meta(pid)})),
};

function sleep(ms) {
    const loop = new GLib.MainLoop(null, false);
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => (loop.quit(), GLib.SOURCE_REMOVE));
    loop.run();
}

let failures = 0;
const check = (name, ok, detail) => {
    if (ok)
        return;
    failures++;
    print(`FAIL ${name} -- ${JSON.stringify(detail)}`);
};

const sent = [];
const reporter = new WindowReporter(pids => sent.push(pids), 2);
reporter.start();
sleep(800);
check('the first list is debounced, sorted and without repeats', JSON.stringify(sent) === '[[10,30]]', sent);
sleep(4000);
check('the full list is sent again while nothing changes',
    sent.length >= 3 && sent.every(p => p.join() === '10,30'), sent);
reporter.stop();
const before = sent.length;
sleep(2500);
check('nothing is sent after stop', sent.length === before, sent);

print(failures ? `${failures} check(s) failed` : 'windows: passed');
System.exit(failures ? 1 : 0);
