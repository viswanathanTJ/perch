// The frame of the hover panel: it centres a card under its pill. It is plain chrome,
// not a menu, so it never takes a grab.
import Clutter from 'gi://Clutter';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const SCREEN_MARGIN = 12;
const SCROLL_STEP = 48;

const adjustmentOf = scroll => scroll.vadjustment ?? scroll.vscroll.adjustment;

export class PerchPopover {
    constructor({activate, hover, key}) {
        this._callbacks = {activate, hover, key};
        this._layer = null;
    }

    get isOpen() {
        return this._layer !== null;
    }

    contains(actor) {
        return !!actor && !!this._layer?.contains(actor);
    }

    /** `card` is {actor, scroll}; the popover destroys it on close. */
    open(anchor, card, {theme}) {
        this.close();
        this._card = card;
        this._x = null;
        this._anchor = anchor;
        this._layer = new St.Widget({
            layout_manager: new Clutter.FixedLayout(),
            reactive: true,
            track_hover: true,
        });
        this.setTheme(theme);
        this._layer.add_child(card.actor);
        const layer = this._layer;
        layer.connect('notify::hover', () => {
            if (layer === this._layer)
                this._callbacks.hover(layer.hover);
        });
        this._layer.connect('key-press-event', (actor, event) => this._callbacks.key(event.get_key_symbol()));
        // A click anywhere but a button or scroll bar opens the window.
        this._layer.connect('captured-event', (actor, event) => {
            if (event.type() === Clutter.EventType.BUTTON_PRESS)
                this._plainPress = !this._onControl(event);
            return Clutter.EVENT_PROPAGATE;
        });
        this._layer.connect('button-release-event', (actor, event) => {
            if (this._plainPress && !this._onControl(event))
                this._callbacks.activate();
            return Clutter.EVENT_STOP;
        });
        Main.layoutManager.addTopChrome(this._layer);
    }

    setTheme(theme) {
        if (this._layer)
            this._layer.style_class = `perch2-popover-layer perch2-${theme}`;
    }

    /**
     * Call after the card's contents change: caps the list to the screen. The card is placed
     * once, so that nothing shifts under a pointer that is aiming at Stop.
     */
    fit() {
        if (!this._layer)
            return;
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const anchor = this._anchor;
        const monitor = Main.layoutManager.findMonitorForActor(anchor) ?? Main.layoutManager.primaryMonitor;
        const [anchorX] = anchor.get_transformed_position();
        const [anchorWidth] = anchor.get_transformed_size();
        const center = anchorX + anchorWidth / 2;
        const [, panelY] = Main.layoutManager.panelBox.get_transformed_position();
        const y = Math.round(panelY + Main.layoutManager.panelBox.height + 2 * scale);
        const margin = SCREEN_MARGIN * scale;

        const {actor, scroll} = this._card;
        const [, cardHeight] = actor.get_preferred_height(-1);
        const [, listHeight] = scroll.get_preferred_height(-1);
        const room = monitor.y + monitor.height - y - 6 * scale - margin - (cardHeight - listHeight);
        const style = `max-height: ${Math.max(0, Math.floor(room / scale))}px;`;
        if (scroll.style !== style)
            scroll.style = style;

        if (this._x !== null)
            return;
        const [, cardWidth] = actor.get_preferred_width(-1);
        const x = this._x = Math.round(Math.max(monitor.x + margin,
            Math.min(center - cardWidth / 2, monitor.x + monitor.width - cardWidth - margin)));
        // The gap above the card belongs to the layer, so the pointer can cross it.
        actor.set_position(0, 6 * scale);
        this._layer.set_position(x, y);
    }

    scrollBy(direction) {
        const adjustment = adjustmentOf(this._card.scroll);
        adjustment.value += direction * SCROLL_STEP;
    }

    close() {
        if (!this._layer)
            return;
        const layer = this._layer;
        // Destroying it emits signals; by then the popover counts as closed.
        this._layer = this._card = this._anchor = null;
        // Run a layout still pending while the layer is on the stage. The shell would
        // otherwise run it after the layer had left, and log criticals.
        layer.get_allocation_box();
        Main.layoutManager.removeChrome(layer);
        layer.destroy();
    }

    _onControl(event) {
        let actor = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, ...event.get_coords());
        for (; actor && actor !== this._layer; actor = actor.get_parent()) {
            if (actor instanceof St.Button || actor instanceof St.ScrollBar)
                return true;
        }
        return false;
    }
}
