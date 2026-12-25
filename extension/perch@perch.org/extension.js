// Perch draws the top bar and the hover panels. All measuring happens in the perchd service.
import Gio from 'gi://Gio';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {PerchClient} from './lib/client.js';
import {TopBar} from './lib/indicator.js';
import {launchPerch} from './lib/launcher.js';
import {barModel, DEFAULT_CONFIG, emptyHistory, nextHistory, resolveTheme} from './lib/model.js';
import {Panels} from './lib/panels.js';
import {WindowReporter} from './lib/windows.js';

export default class PerchExtension extends Extension {
    enable() {
        // A second enable() would otherwise leave the first one's buttons and timers running.
        if (this._bar)
            this.disable();
        this._config = DEFAULT_CONFIG;
        this._totals = null;
        this._history = emptyHistory();
        this._interface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});

        this._bar = new TopBar(this.uuid, {
            activate: () => this._panels.activate(),
            hover: (pill, over) => this._panels?.hover(pill, over),
            keyboard: pill => this._panels.keyboard(pill),
        });
        this._panels = new Panels({
            bar: this._bar,
            client: () => this._client,
            state: () => ({
                config: this._config,
                totals: this._totals,
                theme: resolveTheme(this._config.theme, this._interface.get_string('color-scheme')),
            }),
            launch: launchPerch,
        });
        this._render();

        this._client = new PerchClient({
            onConfig: config => {
                this._config = config;
                this._render();
            },
            onTotals: totals => {
                this._totals = totals;
                this._history = nextHistory(this._history, totals);
                this._render();
            },
            onAppeared: () => this._windows.schedule(),
        });
        this._windows = new WindowReporter(pids => this._client.setWindows(pids));
        this._windows.start();
        this._client.start();
        this._interface.connectObject('changed::color-scheme', () => this._panels.render(),
            'changed::clock-format', () => this._render(), this);
        Main.overview.connectObject('showing', () => this._panels.dismiss(), this);
    }

    disable() {
        Main.overview.disconnectObject(this);
        this._interface.disconnectObject(this);
        this._panels.destroy();
        this._panels = null;
        this._client.stop();
        this._client = null;
        this._windows.stop();
        this._windows = null;
        this._bar.destroy();
        this._bar = null;
        this._interface = null;
        this._config = this._totals = this._history = null;
    }

    _render() {
        const model = barModel(this._totals, this._config, this._history, this._interface.get_string('clock-format'));
        this._bar.render(model, this._config);
        this._panels.render();
    }
}
