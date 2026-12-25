// Tells the daemon which processes own a window; only the shell knows that on Wayland.
import GLib from 'gi://GLib';

const DEBOUNCE_MS = 500;
// The daemon treats a list older than 3 minutes as unknown, so that a disabled
// extension cannot make every app look windowless. This keeps the list fresh.
const RESEND_SECS = 60;

export class WindowReporter {
    constructor(report, resendSecs = RESEND_SECS) {
        this._report = report;
        this._resendSecs = resendSecs;
        this._windows = new Set();
        this._timeoutId = 0;
        this._resendId = 0;
    }

    start() {
        global.display.connectObject('window-created', (display, window) => {
            this._track(window);
            this.schedule();
        }, this);
        for (const actor of global.get_window_actors())
            this._track(actor.meta_window);
        this.schedule();
        this._resendId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, this._resendSecs, () => {
            this._send();
            return GLib.SOURCE_CONTINUE;
        });
    }

    stop() {
        global.display.disconnectObject(this);
        for (const window of this._windows)
            window.disconnectObject(this);
        this._windows.clear();
        if (this._timeoutId)
            GLib.source_remove(this._timeoutId);
        this._timeoutId = 0;
        if (this._resendId)
            GLib.source_remove(this._resendId);
        this._resendId = 0;
    }

    schedule() {
        if (this._timeoutId)
            return;
        this._timeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, DEBOUNCE_MS, () => {
            this._timeoutId = 0;
            this._send();
            return GLib.SOURCE_REMOVE;
        });
    }

    _send() {
        const pids = [...this._windows].map(w => w.get_pid()).filter(pid => pid > 0);
        this._report([...new Set(pids)].sort((a, b) => a - b));
    }

    _track(window) {
        this._windows.add(window);
        window.connectObject('unmanaged', () => {
            window.disconnectObject(this);
            this._windows.delete(window);
            this.schedule();
        }, this);
    }
}
