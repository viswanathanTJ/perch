// Test only: lets the driver act like a user inside a throwaway headless shell.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const TARGET = 'perch@perch.org';

const IFACE = `<node><interface name="org.perch.Test">
  <method name="Screenshot">
    <arg type="s" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/>
    <arg type="i" direction="in"/><arg type="i" direction="in"/>
  </method>
  <method name="Move"><arg type="d" direction="in"/><arg type="d" direction="in"/></method>
  <method name="Click"/>
  <method name="Button"><arg type="b" direction="in"/></method>
  <method name="Key"><arg type="u" direction="in"/><arg type="b" direction="in"/></method>
  <method name="DestroyButtons"/>
  <method name="Frames"><arg type="u" direction="out"/></method>
  <method name="FocusIndicator"/>
  <method name="FocusButton"><arg type="s" direction="in"/></method>
  <method name="EnableAgain"><arg type="s" direction="out"/></method>
  <method name="DropFocus"/>
  <method name="HideOverview"/>
  <method name="QuickSettings"><arg type="b" direction="in"/></method>
  <method name="ColorScheme"><arg type="s" direction="in"/></method>
  <method name="State"><arg type="s" direction="out"/></method>
</interface></node>`;

const rect = actor => {
    const [x, y] = actor.get_transformed_position();
    const [w, h] = actor.get_transformed_size();
    return {x, y, w, h};
};

// What a user can see: hidden actors and their children are skipped.
function walk(actor, visit) {
    visit(actor);
    if (actor instanceof St.Label)
        return;
    for (const child of actor.get_children()) {
        if (child.visible && child.opacity > 0)
            walk(child, visit);
    }
}

const classesOf = actor => (actor.style_class ?? '').split(' ');

function all(actor, wanted) {
    const found = [];
    walk(actor, a => {
        if (a.mapped && wanted(a))
            found.push(a);
    });
    return found;
}

const withClass = (actor, name) => all(actor, a => classesOf(a).includes(name));
const textsOf = actor => all(actor, a => a.text !== undefined).map(a => a.text);
const hex = ({red, green, blue}) => `#${[red, green, blue].map(v => v.toString(16).padStart(2, '0')).join('')}`;

function rowState(row) {
    const [button] = all(row, a => a instanceof St.Button);
    const [lock] = all(row, a => a instanceof St.Icon);
    const [name] = withClass(row, 'perch2-app-name');
    const [value] = withClass(row, 'perch2-strong');
    const [split] = withClass(row, 'perch2-split');
    return {
        name: name?.text,
        // Whether the name had to be shortened to fit.
        cut: name?.clutter_text.get_layout().is_ellipsized(),
        value: value?.text,
        split: split && {text: split.text, spoken: split.accessible_name},
        button: button ? {
            label: button.label,
            spoken: button.accessible_name,
            focused: button.has_key_focus(),
            ...rect(button),
        } : null,
        lock: lock?.accessible_name ?? null,
    };
}

// The graph as drawn: how much of each line was recorded, and where it ends.
function graphState(spark) {
    const graph = spark?.perchGraph;
    return graph && {
        ...rect(spark),
        spoken: spark.accessible_name,
        max: graph.max,
        points: graph.lines.map(l => l.values.filter(v => v !== null).length),
        last: graph.lines.map(l => l.values.at(-1)),
        colors: graph.lines.map(l => l.color),
    };
}

function popoverState(layer) {
    const [card] = withClass(layer, 'perch2-card');
    const [scroll] = withClass(layer, 'perch2-scroll');
    const [spark] = withClass(layer, 'perch2-spark');
    const list = scroll && all(scroll, a => classesOf(a).includes('perch2-list'))[0];
    const background = card?.get_theme_node().get_background_color();
    return {
        ...rect(layer),
        card: card && rect(card),
        classes: classesOf(layer),
        texts: textsOf(layer),
        background: background && hex(background),
        opacity: background && background.alpha / 255,
        radius: card?.get_theme_node().get_border_radius(St.Corner.TOPLEFT),
        foreground: card && hex(card.get_theme_node().get_foreground_color()),
        rows: list ? all(list, a => classesOf(a).includes('perch2-row')).map(rowState) : [],
        facts: list ? all(list, a => classesOf(a).includes('perch2-fact')).map(a => textsOf(a)) : [],
        graph: graphState(spark),
        list: list ? {shown: rect(scroll).h, full: list.get_preferred_height(-1)[1], at: (scroll.vadjustment ?? scroll.vscroll.adjustment).value} : null,
    };
}

const POSITIONS = ['left', 'center', 'right'];
const buttonAt = position => Main.panel.statusArea[`${TARGET}-${position}`] ?? null;
const buttons = () => POSITIONS.map(p => [p, buttonAt(p)]).filter(([, b]) => b);

function buttonState(button) {
    const boxes = {left: Main.panel._leftBox, center: Main.panel._centerBox, right: Main.panel._rightBox};
    const [box, actor] = Object.entries(boxes).find(([, b]) => b === button.container.get_parent()) ?? [];
    const [bar] = withClass(button, 'perch2-bar');
    const [cup] = withClass(button, 'perch2-cup');
    return {
        ...rect(button),
        // The address alone: the rest of the description follows the first label.
        id: `${button}`.split(' ')[0],
        visible: button.visible && button.container.visible,
        box,
        index: actor?.get_children().indexOf(button.container),
        siblings: actor?.get_n_children(),
        name: button.accessible_name,
        texts: textsOf(button),
        drawings: all(button, a => a instanceof St.DrawingArea).length,
        arrows: withClass(button, 'perch2-arrow').length,
        icons: all(button, a => a.perchIcon !== undefined).map(a => a.perchIcon),
        cup: cup ? {name: cup.accessible_name, ...rect(cup)} : null,
        plain: withClass(button, 'perch2-plain').map(rect)[0] ?? null,
        foreground: bar && hex(bar.get_theme_node().get_foreground_color()),
        hotspots: withClass(button, 'perch2-hotspot').map(spot => ({
            ...rect(spot),
            panel: spot.perchPanel,
            open: classesOf(spot).includes('perch2-open'),
        })),
    };
}

export default class PerchTestHelper extends Extension {
    enable() {
        // GNOME 51 has no global Clutter backend; before 47 there is no other.
        const backend = Clutter.get_default_backend?.() ?? global.stage.get_context().get_backend();
        const seat = backend.get_default_seat();
        this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._interface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        this._dbus = Gio.DBusExportedObject.wrapJSObject(IFACE, this);
        this._dbus.export(Gio.DBus.session, '/org/perch/Test');
        this._frames = 0;
        global.stage.connectObject('after-paint', () => this._frames++, this);
    }

    disable() {
        global.stage.disconnectObject(this);
        this._dbus.unexport();
        this._dbus = null;
        this._pointer = null;
        this._keyboard = null;
        this._interface = null;
    }

    ScreenshotAsync([path, x, y, w, h], invocation) {
        const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
        const shooter = new Shell.Screenshot();
        shooter.screenshot_area(x, y, w, h, stream, (source, result) => {
            try {
                source.screenshot_area_finish(result);
                stream.close(null);
                invocation.return_value(null);
            } catch (e) {
                invocation.return_dbus_error('org.perch.Test.Failed', `${e}`);
            }
        });
    }

    Move(x, y) {
        this._pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
    }

    Button(pressed) {
        this._pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY,
            pressed ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED);
    }

    Click() {
        this.Button(true);
        this.Button(false);
    }

    Key(keyval, pressed) {
        this._keyboard.notify_keyval(GLib.get_monotonic_time(), keyval,
            pressed ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
    }

    // As a shell that is shutting down does: the buttons go, the extension stays enabled.
    /** How often the screen has been drawn. */
    Frames() {
        return this._frames;
    }

    DestroyButtons() {
        buttons().forEach(([, button]) => button.destroy());
    }

    FocusIndicator() {
        buttons().at(-1)[1].grab_key_focus();
    }

    FocusButton(position) {
        buttonAt(position).grab_key_focus();
    }

    // What no caller of the shell does: enable() a second time, with no disable() between.
    EnableAgain() {
        try {
            Main.extensionManager.lookup(TARGET).stateObj.enable();
            return '';
        } catch (e) {
            return `${e}`;
        }
    }

    DropFocus() {
        global.stage.set_key_focus(null);
    }

    HideOverview() {
        Main.overview.hide();
    }

    QuickSettings(open) {
        const {menu} = Main.panel.statusArea.quickSettings;
        if (open)
            menu.open();
        else
            menu.close();
    }

    ColorScheme(scheme) {
        this._interface.set_string('color-scheme', scheme);
    }

    State() {
        const state = {
            // The rightmost button, with the contents of them all; `buttons` has each alone.
            indicator: null,
            buttons: {},
            popovers: [],
            modal: Main.modalCount,
            overview: Main.overview.visible,
            focus: this._focus(),
            focusButton: POSITIONS.find(p => buttonAt(p)?.has_key_focus()) ?? null,
            quickSettingsOpen: Main.panel.statusArea.quickSettings?.menu.isOpen ?? false,
            activeMenuIsQuickSettings:
                Main.panel.menuManager.activeMenu === Main.panel.statusArea.quickSettings?.menu,
        };
        for (const [position, button] of buttons())
            state.buttons[position] = buttonState(button);
        const each = Object.values(state.buttons);
        if (each.length) {
            const join = key => each.flatMap(b => b[key]);
            state.indicator = {
                ...each.at(-1),
                texts: join('texts'),
                hotspots: join('hotspots'),
                icons: join('icons'),
                drawings: each.reduce((n, b) => n + b.drawings, 0),
                arrows: each.reduce((n, b) => n + b.arrows, 0),
            };
        }
        for (const actor of Main.layoutManager.uiGroup.get_children()) {
            if (classesOf(actor).includes('perch2-popover-layer'))
                state.popovers.push(popoverState(actor));
        }
        return JSON.stringify(state);
    }

    _focus() {
        const actor = global.stage.get_key_focus();
        if (!actor || actor === global.stage)
            return null;
        if (buttons().some(([, b]) => b === actor))
            return 'indicator';
        if (classesOf(actor).includes('perch2-card'))
            return 'card';
        return actor.accessible_name ?? `${actor}`;
    }
}
