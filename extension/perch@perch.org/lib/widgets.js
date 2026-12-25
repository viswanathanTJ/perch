import Clutter from 'gi://Clutter';
import Pango from 'gi://Pango';
import St from 'gi://St';

export function hbox(styleClass, params = {}) {
    return new St.BoxLayout({style_class: styleClass, ...params});
}

// `vertical` and `orientation` differ across the supported shell versions; the layout manager does not.
export function vbox(styleClass, params = {}) {
    const box = hbox(styleClass, params);
    box.layout_manager.orientation = Clutter.Orientation.VERTICAL;
    return box;
}

export function label(styleClass, text = '', params = {}) {
    const actor = new St.Label({style_class: styleClass, text, y_align: Clutter.ActorAlign.CENTER, ...params});
    // Short fixed words; St leaves letter-spacing out of the width and would cut them off.
    actor.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
    return actor;
}

/**
 * A label that is always as wide as `sample`, so changing numbers do not move the bar.
 * An invisible copy of the sample sets the width, which holds for any font.
 */
export function fixedLabel(styleClass, sample, align) {
    const box = new St.Widget({layout_manager: new Clutter.BinLayout(), y_align: Clutter.ActorAlign.CENTER});
    const ghost = label(styleClass, sample, {opacity: 0, x_align: Clutter.ActorAlign.START, x_expand: true});
    const value = label(styleClass, '', {x_align: align, x_expand: true});
    box.add_child(ghost);
    box.add_child(value);
    return {box, value};
}
