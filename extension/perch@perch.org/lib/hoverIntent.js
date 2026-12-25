// Pure: when the hover panel opens, moves and closes. Timers are passed in so the tests can drive them.

const CLOSE = Symbol('close');

export class HoverIntent {
    constructor({open, close, schedule, cancel, openDelay = 250, switchDelay = 150, closeDelay = 300}) {
        this._open = open;
        this._close = close;
        this._schedule = schedule;
        this._cancel = cancel;
        this._openDelay = openDelay;
        this._switchDelay = switchDelay;
        this._closeDelay = closeDelay;
        this._anchor = null;
        this._overPanel = false;
        this._shown = null;
        this._pinned = false;
        this._timer = null;
        this._next = null;
    }

    /** The anchor whose panel is open, or null. */
    get shown() {
        return this._shown;
    }

    /** Opened from the keyboard: the pointer does not move or close it. */
    get pinned() {
        return this._pinned;
    }

    anchor(actor, over) {
        if (over)
            this._anchor = actor;
        else if (this._anchor === actor)
            this._anchor = null;
        this._update();
    }

    panel(over) {
        this._overPanel = over;
        this._update();
    }

    /** Opens the panel for `actor` at once and keeps it until dismiss(). */
    pin(actor) {
        this._stopTimer();
        this._show(actor);
        this._pinned = this._shown !== null;
    }

    /** Closes at once. The pointer has to leave and come back to open it again. */
    dismiss() {
        this._stopTimer();
        this._anchor = null;
        this._overPanel = false;
        this._pinned = false;
        if (this._shown !== null) {
            this._shown = null;
            this._close();
        }
    }

    _update() {
        if (this._pinned)
            return;
        let next = null;
        if (this._anchor !== null)
            next = this._anchor === this._shown ? null : this._anchor;
        else if (this._shown !== null && !this._overPanel)
            next = CLOSE;
        if (next === this._next)
            return;
        // A new target starts the wait again, so passing over an item does not open it.
        this._stopTimer();
        if (next === null)
            return;
        let delay = this._shown === null ? this._openDelay : this._switchDelay;
        if (next === CLOSE)
            delay = this._closeDelay;
        this._next = next;
        this._timer = this._schedule(delay, () => {
            this._timer = null;
            this._next = null;
            if (next === CLOSE) {
                this._shown = null;
                this._close();
            } else {
                this._show(next);
            }
        });
    }

    _show(actor) {
        const was = this._shown;
        this._shown = this._open(actor) !== false ? actor : null;
        if (this._shown === null && was !== null)
            this._close();
    }

    _stopTimer() {
        if (this._timer !== null)
            this._cancel(this._timer);
        this._timer = null;
        this._next = null;
    }
}
