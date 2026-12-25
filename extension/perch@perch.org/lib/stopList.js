// Pure: what each row of the CPU and memory panels shows and what a press on Stop sends.
// The window does the same in crates/perch/src/stop.rs. Times are in seconds.

export const ARM_SECS = 3;
// A second press sooner than this is a double click, not a confirmation.
const CONFIRM_AFTER_SECS = 0.5;
// SIGKILL follows after 4 s; anything still listed after this is reported.
const STOPPING_SECS = 6;
const FAILED_SECS = 4;

const LABELS = {stop: 'Stop', sure: 'Sure?', stopping: 'Stopping…', stopped: 'Stopped', locked: ''};

// An app keeps its key for as long as its first process lives.
const keyOf = app => String(app.ids[0]);

export class StopList {
    constructor() {
        this._armed = null;
        this._pending = new Map();
        this._failed = new Map();
        this._stopped = new Set();
        this._rows = null;
    }

    get armed() {
        return this._armed;
    }

    disarm() {
        this._armed = null;
    }

    /** Ends the arming a 3 s timer was started for, unless another has replaced it. */
    expire(armed) {
        if (this._armed === armed)
            this._armed = null;
    }

    /** The panel is gone: the next one starts in the daemon's order. */
    leave() {
        this._armed = null;
        this._rows = null;
        this._stopped.clear();
    }

    /** Returns the ids to stop now, or null. */
    press(key, ids, confirm, now) {
        if (this._pending.has(key) || this._stopped.has(key))
            return null;
        const armed = this._armed?.key === key && now - this._armed.at < ARM_SECS ? this._armed : null;
        if (armed && now - armed.at < CONFIRM_AFTER_SECS)
            return null;
        this._armed = null;
        this._failed.delete(key);
        if (!armed && confirm) {
            this._armed = {key, ids: [...ids], at: now};
            return null;
        }
        const send = armed ? armed.ids : [...ids];
        this._pending.set(key, {ids: send, at: now});
        return send;
    }

    /** The daemon's answer to Stop, or null when there was none. */
    answered(key, results, now) {
        const refused = results?.find(r => r.outcome === 'protected' || r.outcome === 'failed');
        if (results && !refused)
            return;
        this._pending.delete(key);
        this._failed.set(key, {label: refused?.outcome === 'protected' ? 'Protected' : 'Failed', at: now});
    }

    /**
     * The rows to show for the daemon's latest list, which may be null. While a row is
     * armed, or `hold` is set, rows stay where they are.
     */
    rows(apps, hold, now) {
        if (apps)
            this._settle(apps, now);
        for (const [key, {at}] of this._failed) {
            if (now - at >= FAILED_SECS)
                this._failed.delete(key);
        }
        const held = this._rows && (hold || this._armed || !apps);
        if (held) {
            const latest = new Map((apps ?? []).map(a => [keyOf(a), a]));
            this._rows = this._rows.map(old => latest.get(keyOf(old)) ?? old);
        } else {
            this._rows = apps && [...apps];
        }
        return this._rows && this._rows.map(app => {
            const key = keyOf(app);
            const state = this._state(key, app);
            return {key, app, state, label: state === 'failed' ? this._failed.get(key).label : LABELS[state]};
        });
    }

    _settle(apps, now) {
        const listed = new Set(apps.flatMap(a => a.ids));
        // It had only dropped off the end of the list.
        for (const app of apps)
            this._stopped.delete(keyOf(app));
        for (const [key, {ids, at}] of this._pending) {
            if (!ids.some(id => listed.has(id))) {
                this._pending.delete(key);
                this._stopped.add(key);
            } else if (now - at >= STOPPING_SECS) {
                this._pending.delete(key);
                this._failed.set(key, {label: 'Failed', at: now});
            }
        }
    }

    _state(key, app) {
        if (this._stopped.has(key))
            return 'stopped';
        if (this._pending.has(key))
            return 'stopping';
        if (this._failed.has(key))
            return 'failed';
        if (app.protected !== null)
            return 'locked';
        return this._armed?.key === key ? 'sure' : 'stop';
    }
}
