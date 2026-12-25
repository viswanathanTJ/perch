// Run with: gjs -m extension/tests/stopList.test.js
import System from 'system';
import {StopList} from '../perch@perch.org/lib/stopList.js';

let failures = 0;
let count = 0;

function test(name, body) {
    count++;
    try {
        body();
    } catch (e) {
        failures++;
        print(`FAIL ${name}\n  ${e.message}\n  ${e.stack.split('\n')[1]}`);
    }
}

function eq(actual, expected) {
    const a = JSON.stringify(actual);
    const b = JSON.stringify(expected);
    if (a !== b)
        throw new Error(`expected ${b}, got ${a}`);
}

const app = (pid, over = {}) => ({name: `app ${pid}`, protected: null, ids: [`${pid}:1`, `${pid + 1}:1`], ...over});
const [a, b, c] = [app(10), app(20), app(30, {protected: 'system'})];
const KEY = '10:1';
const states = rows => rows.map(r => r.state);
const order = rows => rows.map(r => r.key);
const listed = () => {
    const list = new StopList();
    list.rows([a, b, c], false, 0);
    return list;
};

test('protected apps are locked and the rest can be stopped', () => {
    eq(states(listed().rows([a, b, c], false, 0)), ['stop', 'stop', 'locked']);
});

test('the first press arms, the second sends the ids of the first', () => {
    const list = listed();
    eq(list.press(KEY, a.ids, true, 1), null);
    eq(list.rows([a, b, c], false, 1)[0].label, 'Sure?');
    eq(list.press(KEY, ['99:1'], true, 1.6), ['10:1', '11:1']);
    eq(list.rows([a, b, c], false, 1.6)[0].label, 'Stopping…');
});

test('a second press within half a second does nothing', () => {
    const list = listed();
    list.press(KEY, a.ids, true, 1);
    eq([list.press(KEY, a.ids, true, 1.49), !!list.armed], [null, true]);
    eq(list.press(KEY, a.ids, true, 1.5), a.ids);
});

test('the ids are copied at the first press', () => {
    const list = listed();
    const ids = [...a.ids];
    list.press(KEY, ids, true, 1);
    ids.push('99:1');
    eq(list.press(KEY, ids, true, 2), ['10:1', '11:1']);
});

test('one press is enough with confirm off', () => {
    eq(listed().press(KEY, a.ids, false, 1), a.ids);
});

test('one row is armed at a time, and a press after 3 s only arms again', () => {
    const list = listed();
    list.press(KEY, a.ids, true, 1);
    list.press('20:1', b.ids, true, 2);
    eq(states(list.rows([a, b, c], false, 2)), ['stop', 'sure', 'locked']);
    eq(list.press(KEY, a.ids, true, 3), null);
    eq(list.press(KEY, a.ids, true, 6.1), null);
    eq(list.press(KEY, a.ids, true, 7), a.ids);
});

test('the timer of an earlier arming leaves a newer one alone', () => {
    const list = listed();
    list.press(KEY, a.ids, true, 1);
    const first = list.armed;
    list.disarm();
    eq(list.armed, null);
    list.press(KEY, a.ids, true, 2);
    list.expire(first);
    eq(!!list.armed, true);
    list.expire(list.armed);
    eq(list.armed, null);
});

test('rows keep their places while armed, and take new ones after', () => {
    const list = listed();
    eq(order(list.rows([b, a, c], false, 0)), ['20:1', '10:1', '30:1']);
    list.press('20:1', b.ids, true, 1);
    const fresh = {...a, cpu: 90};
    const rows = list.rows([fresh, c, b], false, 2);
    eq(order(rows), ['20:1', '10:1', '30:1']);
    eq(rows[1].app.cpu, 90);
    list.disarm();
    eq(order(list.rows([fresh, c, b], false, 3)), ['10:1', '30:1', '20:1']);
});

test('rows keep their places while held by the pointer or keyboard', () => {
    const list = listed();
    eq(order(list.rows([c, b, a], true, 1)), ['10:1', '20:1', '30:1']);
    eq(order(list.rows([b], true, 2)), ['10:1', '20:1', '30:1']);
    eq(order(list.rows([c, b, a], false, 3)), ['30:1', '20:1', '10:1']);
});

test('a missing list keeps what is shown', () => {
    const list = new StopList();
    eq(list.rows(null, false, 0), null);
    list.rows([a], false, 0);
    eq(order(list.rows(null, false, 1)), [KEY]);
});

test('a stopped app is marked until the list moves on', () => {
    const list = listed();
    list.press(KEY, a.ids, false, 1);
    eq(states(list.rows([b, c], true, 2)), ['stopped', 'stop', 'locked']);
    eq(list.press(KEY, a.ids, false, 2), null);
    eq(order(list.rows([b, c], false, 3)), ['20:1', '30:1']);
});

test('an app that only dropped off the list is offered again', () => {
    const list = listed();
    list.press(KEY, a.ids, false, 1);
    list.rows([b], false, 2);
    eq(states(list.rows([b, a], false, 3)), ['stop', 'stop']);
});

test('one process left of an app means it is still stopping', () => {
    const list = listed();
    list.press(KEY, a.ids, false, 1);
    eq(states(list.rows([{...a, ids: ['11:1']}], false, 2)), ['stop']);
    eq(states(list.rows([{...a, ids: ['10:1']}], false, 3)), ['stopping']);
});

test('an app still there after 6 s is reported, then offered again', () => {
    const list = listed();
    list.press(KEY, a.ids, false, 1);
    eq(states(list.rows([a], false, 6.9)), ['stopping']);
    eq(list.rows([a], false, 7).map(r => [r.state, r.label]), [['failed', 'Failed']]);
    eq(states(list.rows([a], false, 11)), ['stop']);
});

test('refusals and a silent daemon are shown', () => {
    const list = listed();
    const after = results => {
        list.press(KEY, a.ids, false, 1);
        list.answered(KEY, results, 2);
        const [row] = list.rows([a], false, 2);
        list.rows([a], false, 9);
        return row.label;
    };
    eq(after([{id: '10:1', outcome: 'signalled'}, {id: '11:1', outcome: 'protected'}]), 'Protected');
    eq(after([{id: '10:1', outcome: 'failed'}]), 'Failed');
    eq(after(null), 'Failed');
    eq(after([{id: '10:1', outcome: 'signalled'}, {id: '11:1', outcome: 'already-gone'}]), 'Stopping…');
});

test('leaving disarms and drops the held order, but not what is being stopped', () => {
    const list = listed();
    list.press(KEY, a.ids, false, 1);
    list.press('20:1', b.ids, true, 1);
    list.leave();
    eq(list.armed, null);
    const rows = list.rows([b, a], true, 2);
    eq([order(rows), states(rows)], [['20:1', '10:1'], ['stop', 'stopping']]);
});

print(`${count - failures}/${count} tests passed`);
System.exit(failures ? 1 : 0);
