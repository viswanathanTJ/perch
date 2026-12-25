// The daemon on the session bus. Every call is async; a missing or slow daemon only means null data.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {
    parseConfig, parseHardware, parseHistory, parseStopResults, parseTopApps, parseTotals, startsAtLogin,
} from './model.js';

const BUS_NAME = 'org.perch.Monitor1';
const OBJECT_PATH = '/org/perch/Monitor1';
const INTERFACE = BUS_NAME;
const CALL_TIMEOUT_MS = 5000;
const MAX_RETRY_SECS = 30;

export class PerchClient {
    constructor({onConfig, onTotals, onAppeared}) {
        this._callbacks = {onConfig, onTotals, onAppeared};
        this._signals = [];
        this._refreshSecs = 2;
        this._retrySecs = 1;
        this._retryId = 0;
        this._staleId = 0;
        this._watchId = 0;
        this._owned = false;
        this._asking = new Map();
    }

    start() {
        this._cancellable = new Gio.Cancellable();
        this._bus = Gio.DBus.session;
        // Calling the daemon starts it, so nothing may until the user's choice is known.
        this._autoStart = false;
        const cancellable = this._cancellable;
        const path = GLib.build_filenamev([GLib.get_user_config_dir(), 'perch', 'config.toml']);
        Gio.File.new_for_path(path).load_contents_async(cancellable, (file, result) => {
            let text = '';
            try {
                const [, contents] = file.load_contents_finish(result);
                text = new TextDecoder().decode(contents);
            } catch {
                // No config file yet, so the default applies.
            }
            if (!cancellable.is_cancelled())
                this._connect(startsAtLogin(text));
        });
    }

    _connect(autoStart) {
        this._autoStart = autoStart;
        this._subscribe('Totals', text => this._receiveTotals(text));
        this._subscribe('ConfigChanged', text => this._receiveConfig(text));
        this._watchId = Gio.bus_watch_name_on_connection(this._bus, BUS_NAME, Gio.BusNameWatcherFlags.NONE,
            () => {
                this._owned = true;
                this._clearRetry();
                this._sync();
                this._callbacks.onAppeared();
            },
            () => {
                this._owned = false;
                this._lost();
                this._retryLater();
            });
        if (autoStart)
            this._sync();
    }

    stop() {
        this._cancellable.cancel();
        for (const id of this._signals)
            this._bus.signal_unsubscribe(id);
        this._signals = [];
        if (this._watchId)
            Gio.bus_unwatch_name(this._watchId);
        this._watchId = 0;
        this._owned = false;
        this._clearRetry();
        this._clearStale();
        this._syncing = false;
        this._asking.clear();
        this._bus = null;
    }

    /** `by` is `cpu`, `memory`, `disk` or `network`. */
    topApps(by, rows, callback) {
        this._ask(`GetTopApps ${by}`, 'GetTopApps', new GLib.Variant('(su)', [by, rows]), parseTopApps, callback);
    }

    hardware(callback) {
        this._ask('GetHardware', 'GetHardware', null, parseHardware, callback);
    }

    /** The last five minutes. */
    history(callback) {
        this._ask('GetHistory', 'GetHistory', new GLib.Variant('(s)', ['five-minutes']), parseHistory, callback);
    }

    /** The daemon's Stop. Calls back with one result per id, or null when it did not answer. */
    stopProcesses(ids, callback) {
        this._call('Stop', new GLib.Variant('(s)', [JSON.stringify(ids)]),
            (text, error) => callback(error ? null : parseStopResults(text)));
    }

    // Calls back with what was asked for, or null when it cannot be had. One request per key
    // at a time; whoever asks meanwhile gets its answer too.
    _ask(key, method, parameters, parse, callback) {
        const waiting = this._asking.get(key);
        if (waiting) {
            waiting.add(callback);
            return;
        }
        const callbacks = new Set([callback]);
        this._asking.set(key, callbacks);
        this._call(method, parameters, (text, error) => {
            this._asking.delete(key);
            const answer = error ? null : parse(text);
            callbacks.forEach(done => done(answer));
        });
    }

    setWindows(pids) {
        this._call('SetWindows', new GLib.Variant('(au)', [pids]), () => {});
    }

    _subscribe(signal, handler) {
        this._signals.push(this._bus.signal_subscribe(BUS_NAME, INTERFACE, signal, OBJECT_PATH, null,
            Gio.DBusSignalFlags.NONE, (connection, sender, path, iface, name, parameters) => {
                if (parameters.get_type_string() === '(s)')
                    handler(parameters.deepUnpack()[0]);
            }));
    }

    /** `done(reply, error)` is skipped once stop() has run. */
    _call(method, parameters, done) {
        const cancellable = this._cancellable;
        this._bus.call(BUS_NAME, OBJECT_PATH, INTERFACE, method, parameters, null,
            this._autoStart ? Gio.DBusCallFlags.NONE : Gio.DBusCallFlags.NO_AUTO_START,
            CALL_TIMEOUT_MS, cancellable, (bus, result) => {
                let reply = null;
                let failure = null;
                try {
                    [reply] = bus.call_finish(result).deepUnpack();
                } catch (e) {
                    failure = e;
                }
                if (!cancellable.is_cancelled())
                    done(reply, failure);
            });
    }

    // With start-at-login on, this is also what starts the daemon, through D-Bus activation.
    _sync() {
        if (this._syncing)
            return;
        this._syncing = true;
        const failed = () => {
            this._syncing = false;
            this._lost();
            this._retryLater();
        };
        this._call('GetConfig', null, (config, configError) => {
            if (configError) {
                failed();
                return;
            }
            this._receiveConfig(config);
            this._call('GetTotals', null, (totals, totalsError) => {
                if (totalsError) {
                    failed();
                    return;
                }
                this._syncing = false;
                this._retrySecs = 1;
                this._receiveTotals(totals);
            });
        });
    }

    _receiveConfig(text) {
        const config = parseConfig(text);
        if (!config)
            return;
        this._refreshSecs = config.refresh_secs;
        this._callbacks.onConfig(config);
    }

    _receiveTotals(text) {
        const totals = parseTotals(text);
        if (!totals)
            return;
        this._clearStale();
        const patience = Math.max(3 * this._refreshSecs + 2, 6);
        this._staleId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, patience, () => {
            this._staleId = 0;
            this._lost();
            this._sync();
            return GLib.SOURCE_REMOVE;
        });
        this._callbacks.onTotals(totals);
    }

    _lost() {
        this._clearStale();
        this._callbacks.onTotals(null);
    }

    _retryLater() {
        // Without auto-start there is nothing to retry until someone else runs the daemon.
        if (this._retryId || !(this._autoStart || this._owned))
            return;
        this._retryId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, this._retrySecs, () => {
            this._retryId = 0;
            this._sync();
            return GLib.SOURCE_REMOVE;
        });
        this._retrySecs = Math.min(this._retrySecs * 2, MAX_RETRY_SECS);
    }

    _clearRetry() {
        if (this._retryId)
            GLib.source_remove(this._retryId);
        this._retryId = 0;
    }

    _clearStale() {
        if (this._staleId)
            GLib.source_remove(this._staleId);
        this._staleId = 0;
    }
}
