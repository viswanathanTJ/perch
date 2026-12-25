// What the hover panels do: open and close, fetch only while open, Stop, and the keyboard.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {detailCard, listCard} from './cards.js';
import {HoverIntent} from './hoverIntent.js';
import {advanceGraph, detailModel, graphModel, healthModel, listModel, makeGraph} from './model.js';
import {PerchPopover} from './popover.js';
import {ARM_SECS, StopList} from './stopList.js';

const REFRESH_SECS = 2;
// These show facts from GetHardware; the others list apps.
const DETAILS = ['temperature', 'battery'];

const now = () => GLib.get_monotonic_time() / 1e6;

export class Panels {
    /** `state()` returns {config, totals, theme}; `client()` the daemon client. */
    constructor({bar, client, state, launch}) {
        this._bar = bar;
        this._client = client;
        this._state = state;
        this._launch = launch;
        this._timers = new Set();
        this._pollId = 0;
        this._kind = null;
        this._card = null;
        this._data = null;
        this._failed = false;
        // The five minutes behind every panel, fetched when the first one opens.
        this._graph = null;
        this._session = null;
        this._stops = new StopList();

        this._hover = new HoverIntent({
            open: anchor => this._open(anchor),
            close: () => this._close(),
            schedule: (ms, fn) => this._schedule(ms, fn),
            cancel: id => this._cancel(id),
        });
        this._popover = new PerchPopover({
            activate: () => this.activate(),
            hover: over => {
                // Leaving the panel disarms, unless the keyboard holds it.
                if (!over && !this._hover.pinned && this._stops.armed) {
                    this._stops.disarm();
                    this.render();
                }
                this._hover.panel(over);
            },
            key: symbol => this._key(symbol),
        });
    }

    destroy() {
        this._hover.dismiss();
        for (const id of this._timers)
            GLib.source_remove(id);
        this._timers.clear();
    }

    activate() {
        this._hover.dismiss();
        this._launch();
    }

    hover(anchor, over) {
        if (anchor)
            this._hover.anchor(anchor, over);
        else
            this._hover.dismiss();
    }

    dismiss() {
        this._hover.dismiss();
    }

    /** Opens the panel of `anchor` and gives it the keyboard. */
    keyboard(anchor) {
        global.stage.disconnectObject(this);
        // Switching panels: park the focus on the button while the old card goes.
        if (this._popover.contains(global.stage.get_key_focus()))
            anchor.perchIndicator.grab_key_focus();
        this._hover.pin(anchor);
        if (!this._hover.pinned)
            return;
        this._card.actor.grab_key_focus();
        // Checked a moment later: the focus also leaves while Clutter is hiding an actor,
        // and destroying the panel from inside that takes the shell down.
        global.stage.connectObject('notify::key-focus', () => this._schedule(0, () => {
            if (this._hover.pinned && !this._popover.contains(global.stage.get_key_focus()))
                this._hover.dismiss();
        }), this);
    }

    render() {
        if (!this._popover.isOpen)
            return;
        // Its item lost its reading, so there is nothing left to hang the panel from.
        if (this._hover.shown && !this._hover.shown.visible) {
            this.dismiss();
            return;
        }
        const {config, totals, theme} = this._state();
        const kind = this._kind;
        this._popover.setTheme(theme);
        if (DETAILS.includes(kind)) {
            this._card.update(detailModel(totals, kind, this._data));
        } else {
            const rows = this._stops.rows(this._data?.slice(0, config.bar.top_apps) ?? null, this._card.busy(), now());
            const health = kind === 'network' ? healthModel(totals, config) : null;
            this._card.update(listModel(totals, kind, rows, this._failed, config), health);
        }
        this._graph = advanceGraph(this._graph, totals, now());
        this._card.draw(graphModel(this._graph, kind, totals, theme));
        this._popover.fit();
    }

    _open(anchor) {
        // Another panel menu has the user's attention.
        if (Main.panel.menuManager.activeMenu || Main.overview.visible)
            return false;
        this._stopPolling();
        this._stops.leave();
        const kind = this._kind = anchor.perchPanel;
        const details = DETAILS.includes(kind);
        this._data = details ? undefined : null;
        this._failed = false;
        const card = this._card = details ? detailCard(kind) : listCard(kind, (key, ids) => this._press(key, ids));
        this._popover.open(anchor, card, {theme: this._state().theme});
        this._bar.setOpen(anchor);
        if (!this._graph)
            this._fetchHistory();
        this.render();
        if (details) {
            this._client().hardware(hardware => {
                if (this._card !== card)
                    return;
                this._data = hardware;
                this.render();
            });
            return true;
        }
        this._ask();
        this._pollId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, REFRESH_SECS, () => {
            this._ask();
            return GLib.SOURCE_CONTINUE;
        });
        return true;
    }

    // Kept until the panels close, and continued from Totals. The panel does not wait for it.
    _fetchHistory() {
        this._graph = makeGraph(null, now());
        const asked = this._session = {};
        this._client().history(history => {
            // Closed, or closed and opened again, since it was asked for.
            if (!history || this._session !== asked)
                return;
            this._graph = makeGraph(history, now());
            this.render();
        });
    }

    _close() {
        global.stage.disconnectObject(this);
        // Let go first: an actor that loses the focus on its way off the stage cannot restyle.
        if (this._popover.contains(global.stage.get_key_focus()))
            global.stage.set_key_focus(null);
        this._stopPolling();
        this._popover.close();
        this._bar.setOpen(null);
        this._stops.leave();
        this._card = this._data = this._kind = this._graph = this._session = null;
    }

    _stopPolling() {
        if (this._pollId)
            GLib.source_remove(this._pollId);
        this._pollId = 0;
    }

    _ask() {
        const kind = this._kind;
        this._client().topApps(kind, this._state().config.bar.top_apps, apps => {
            if (this._kind !== kind)
                return;
            // A missed reading keeps the rows on screen.
            this._data = apps ?? this._data;
            this._failed = apps === null;
            this.render();
        });
    }

    _press(key, ids) {
        const before = this._stops.armed;
        const send = this._stops.press(key, ids, this._state().config.confirm_stop, now());
        const {armed} = this._stops;
        if (armed && armed !== before) {
            this._schedule(ARM_SECS * 1000, () => {
                this._stops.expire(armed);
                this.render();
            });
        }
        if (send) {
            this._client().stopProcesses(send, results => {
                this._stops.answered(key, results, now());
                this.render();
            });
        }
        this.render();
    }

    _key(symbol) {
        const {actor} = this._card;
        const focus = global.stage.get_key_focus();
        switch (symbol) {
        case Clutter.KEY_Escape:
            this._hover.shown.perchIndicator.grab_key_focus();
            this._hover.dismiss();
            break;
        case Clutter.KEY_Down:
        case Clutter.KEY_Tab:
            this._move(1);
            break;
        case Clutter.KEY_Up:
        case Clutter.KEY_ISO_Left_Tab:
            this._move(-1);
            break;
        case Clutter.KEY_Left:
        case Clutter.KEY_Right: {
            const spots = this._bar.hotspots;
            const step = symbol === Clutter.KEY_Right ? 1 : -1;
            const next = spots[(spots.indexOf(this._hover.shown) + step + spots.length) % spots.length];
            if (next && next !== this._hover.shown)
                this.keyboard(next);
            break;
        }
        case Clutter.KEY_Return:
        case Clutter.KEY_KP_Enter:
        case Clutter.KEY_space:
            // The Stop buttons take these themselves.
            if (focus !== actor)
                return Clutter.EVENT_PROPAGATE;
            this.activate();
            break;
        default:
            return Clutter.EVENT_PROPAGATE;
        }
        return Clutter.EVENT_STOP;
    }

    // The card itself comes before the first button, so that Enter there opens the window.
    _move(step) {
        const buttons = this._card.buttons();
        if (!buttons.length) {
            this._popover.scrollBy(step);
            return;
        }
        const stops = [this._card.actor, ...buttons];
        const at = Math.max(0, stops.indexOf(global.stage.get_key_focus()));
        stops[(at + step + stops.length) % stops.length].grab_key_focus();
    }

    _schedule(ms, fn) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._timers.delete(id);
            fn();
            return GLib.SOURCE_REMOVE;
        });
        this._timers.add(id);
        return id;
    }

    _cancel(id) {
        if (this._timers.delete(id))
            GLib.source_remove(id);
    }
}
