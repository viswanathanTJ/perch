// The top-bar buttons, one per part of the panel in use. They draw what barModel() says.
import Clutter from 'gi://Clutter';
import GObject from 'gi://GObject';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

import {canvas, icon, paintBar, paintGraph, paintRing} from './draw.js';
import {hoverGroups, POSITIONS, widestRate} from './model.js';
import {fixedLabel, hbox, label, vbox} from './widgets.js';

const PAINTERS = {
    ring: ['perch2-ring', 14, 14, paintRing],
    bar: ['perch2-vbar', 5, 14, paintBar],
    graph: ['perch2-graph', 30, 14, paintGraph],
};

// Quieter than the values, in whatever colour the panel uses for text.
const DIM = 180;

const meterArea = type => canvas(...PAINTERS[type]);

/** Network down and up, stacked or side by side. */
function ratePair(network, mark) {
    const stacked = network.two_lines;
    const box = stacked ? vbox('perch2-rates', {y_align: Clutter.ActorAlign.CENTER}) : hbox('perch2-rates-inline');
    const values = [0, 1].map(index => {
        const row = hbox(stacked ? 'perch2-rate-row' : 'perch2-rate-inline');
        const cell = fixedLabel(stacked ? 'perch2-rate' : 'perch2-rate perch2-rate-large', widestRate(network),
            Clutter.ActorAlign.END);
        if (mark)
            row.add_child(mark(index, stacked));
        row.add_child(cell.box);
        box.add_child(row);
        return cell.value;
    });
    return {box, values};
}

function setLevel(actor, level) {
    for (const name of ['amber', 'red']) {
        if (level === name)
            actor.add_style_class_name(`perch2-${name}`);
        else
            actor.remove_style_class_name(`perch2-${name}`);
    }
}

const SAMPLES = {temperature: '88 °C'};

/** CPU, RAM, swap, disk, temperature and battery. */
function numberWidget(item) {
    const box = hbox(item.meter?.type === 'bar' ? 'perch2-item perch2-item-tight' : 'perch2-item');
    const picture = item.icon ? icon(item.icon) : null;
    if (picture)
        box.add_child(picture);
    if (item.word)
        box.add_child(label('perch2-word', item.word, {opacity: DIM}));
    const meter = item.meter ? meterArea(item.meter.type) : null;
    if (meter)
        box.add_child(meter);

    let value = null;
    if (item.value !== null) {
        const cell = fixedLabel('perch2-value', SAMPLES[item.kind] ?? '88%', Clutter.ActorAlign.START);
        box.add_child(cell.box);
        value = cell.value;
    }

    return {
        box,
        update(next) {
            box.visible = next.visible;
            if (picture && next.icon) {
                picture.data = next.icon;
                picture.perchIcon = next.icon;
            }
            if (meter)
                meter.data = next.meter;
            if (value) {
                value.text = next.value;
                setLevel(value, next.level);
            }
        },
    };
}

function ringWidget() {
    const meter = meterArea('ring');
    return {box: meter, update: next => (meter.data = next.meter)};
}

function networkWidget(item, network) {
    const arrow = (index, stacked) =>
        icon(['down', 'up'][index], stacked ? 'perch2-arrow' : 'perch2-arrow perch2-arrow-large');
    const pair = ratePair(network, item.arrows ? arrow : null);
    return {
        box: pair.box,
        update(next) {
            pair.values[0].text = next.down;
            pair.values[1].text = next.up;
        },
    };
}

const PerchIndicator = GObject.registerClass(
class PerchIndicator extends PanelMenu.Button {
    _init(position, {activate, hover, keyboard}) {
        super._init(0.5, 'System monitor', true);
        // With any menu, even the dummy one, the panel's menu manager would take a
        // grab on this button when the pointer crosses it while another menu is open.
        this.setMenu(null);
        this._callbacks = {activate, hover, keyboard};
        this.perchPosition = position;
        this.add_style_class_name('perch2-button');
        this._bar = hbox('perch2-bar');
        // Some shell themes have a light panel.
        this._bar.connect('style-changed', () => {
            const {red, green, blue} = this._bar.get_theme_node().get_foreground_color();
            if (red + green + blue < 3 * 128)
                this._bar.add_style_class_name('perch2-on-light');
            else
                this._bar.remove_style_class_name('perch2-on-light');
        });
        this.add_child(this._bar);
        this._items = hbox('');
        this._cup = icon('cup', 'perch2-icon perch2-cup');
        this._plain = icon('perch', 'perch2-icon perch2-plain');
        this._cup.visible = this._plain.visible = false;
        this._bar.add_child(this._items);
        this._bar.add_child(this._cup);
        this._bar.add_child(this._plain);
        this._widgets = [];
        this._hotspots = [];
        this._layoutKey = null;
        this.connect('destroy', () => {
            this._widgets = null;
            this._hotspots = [];
        });

        this.connect('button-press-event', (actor, event) =>
            event.get_button() === Clutter.BUTTON_PRIMARY ? Clutter.EVENT_STOP : Clutter.EVENT_PROPAGATE);
        this.connect('button-release-event', (actor, event) => {
            if (event.get_button() !== Clutter.BUTTON_PRIMARY)
                return Clutter.EVENT_PROPAGATE;
            this._callbacks.activate();
            return Clutter.EVENT_STOP;
        });
        this.connect('touch-event', (actor, event) => {
            if (event.type() === Clutter.EventType.TOUCH_END)
                this._callbacks.activate();
            return Clutter.EVENT_STOP;
        });
        this.connect('key-press-event', (actor, event) => {
            const symbol = event.get_key_symbol();
            if (symbol === Clutter.KEY_Down) {
                const [first] = this.hotspots;
                if (first)
                    this._callbacks.keyboard(first);
                return Clutter.EVENT_STOP;
            }
            if (![Clutter.KEY_Return, Clutter.KEY_KP_Enter, Clutter.KEY_space].includes(symbol))
                return Clutter.EVENT_PROPAGATE;
            this._callbacks.activate();
            return Clutter.EVENT_STOP;
        });
    }

    get destroyed() {
        return !this._widgets;
    }

    render(spec, config) {
        if (this.destroyed)
            return;
        const items = config.bar.items.filter(i => i.position === this.perchPosition);
        const key = JSON.stringify([items, config.network]);
        if (key !== this._layoutKey) {
            this._build(spec.items, config);
            this._layoutKey = key;
        }
        spec.items.forEach((item, i) => this._widgets[i].update(item));
        this._cup.visible = spec.cup !== null;
        this._cup.accessible_name = spec.cup ?? '';
        this._plain.visible = spec.plain;
        this.accessible_name = spec.name;
        this.visible = this.container.visible = spec.visible;
    }

    /** The pills that open a panel and can be seen, left to right. */
    get hotspots() {
        return !this.destroyed && this.visible ? this._hotspots.filter(spot => spot.visible) : [];
    }

    /** Marks the pill whose popover is showing. */
    setOpen(hotspot) {
        for (const spot of this._hotspots) {
            if (spot === hotspot)
                spot.add_style_class_name('perch2-open');
            else
                spot.remove_style_class_name('perch2-open');
        }
    }

    _build(items, config) {
        // Lets the owner drop a popover anchored to a pill that is about to go.
        this._callbacks.hover(null, false);
        this._items.destroy_all_children();
        this._hotspots = [];
        this._widgets = items.map(item => {
            if (item.kind === 'ring')
                return ringWidget();
            if (item.kind === 'network')
                return networkWidget(item, config.network);
            return numberWidget(item);
        });
        for (const {panel, indexes} of hoverGroups(items.map(i => i.kind))) {
            const boxes = indexes.map(i => this._widgets[i].box);
            if (!panel) {
                boxes[0].add_style_class_name('perch2-slot');
                this._items.add_child(boxes[0]);
                continue;
            }
            // A single item is its own pill, so that hiding it hides the pill.
            const pill = panel === 'network' ? hbox('perch2-net-pill') : boxes[0];
            if (panel === 'network')
                boxes.forEach(box => pill.add_child(box));
            for (const name of ['perch2-slot', 'perch2-pill', 'perch2-hotspot'])
                pill.add_style_class_name(name);
            pill.reactive = true;
            pill.track_hover = true;
            pill.y_align = Clutter.ActorAlign.CENTER;
            pill.perchPanel = panel;
            pill.perchIndicator = this;
            pill.connect('notify::hover', () => this._callbacks.hover(pill, pill.hover));
            this._hotspots.push(pill);
            this._items.add_child(pill);
        }
    }
});

/** Perch's buttons in the panel, made and removed as items move between its three parts. */
export class TopBar {
    constructor(uuid, callbacks) {
        this._uuid = uuid;
        this._callbacks = callbacks;
        this._buttons = new Map();
    }

    /** `model` is a barModel(). */
    render(model, config) {
        // A shell that is shutting down destroys the buttons without disabling the
        // extension. New ones would go into a panel that is going too.
        if ([...this._buttons.values()].some(button => button.destroyed))
            return;
        for (const [position, button] of this._buttons) {
            if (model.some(spec => spec.position === position))
                continue;
            this._callbacks.hover(null, false);
            button.destroy();
            this._buttons.delete(position);
        }
        for (const spec of model)
            (this._buttons.get(spec.position) ?? this._add(spec.position)).render(spec, config);
    }

    /** The pills of all buttons, left to right across the panel. */
    get hotspots() {
        return POSITIONS.flatMap(position => this._buttons.get(position)?.hotspots ?? []);
    }

    setOpen(hotspot) {
        this._buttons.forEach(button => button.setOpen(hotspot));
    }

    destroy() {
        for (const button of this._buttons.values()) {
            if (!button.destroyed)
                button.destroy();
        }
        this._buttons.clear();
    }

    _add(position) {
        const role = `${this._uuid}-${position}`;
        // The panel refuses a role twice. One still there was left by an enable() cut short.
        Main.panel.statusArea[role]?.destroy();
        const button = new PerchIndicator(position, this._callbacks);
        // Before the system menu on the right; after what is there elsewhere. These boxes are
        // the same in GNOME 45 to 50.
        const box = {left: Main.panel._leftBox, center: Main.panel._centerBox}[position];
        Main.panel.addToStatusArea(role, button, box ? box.get_n_children() : 0, position);
        this._buttons.set(position, button);
        return button;
    }
}
