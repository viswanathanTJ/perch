// The hover panel's card: a heading, the last five minutes, and then the apps with Stop, or
// the facts of the temperature and the battery. The network card adds the internet's health.
import Clutter from 'gi://Clutter';
import Pango from 'gi://Pango';
import St from 'gi://St';
import {ensureActorVisibleInScrollView} from 'resource:///org/gnome/shell/misc/animationUtils.js';

import {sparkline} from './draw.js';
import {hbox, label, vbox} from './widgets.js';

/** A fixed-width column; the child has to expand for its alignment to apply. */
function column(styleClass, child, align) {
    child.x_expand = true;
    child.x_align = align;
    return new St.Bin({style_class: styleClass, child});
}

/** A label that shows "…" when the card is too narrow for it. */
function cut(styleClass, text = '', params = {}) {
    const actor = label(styleClass, text, params);
    actor.clutter_text.ellipsize = Pango.EllipsizeMode.END;
    return actor;
}

function header() {
    const title = label('perch2-title', '', {x_expand: true});
    const value = label('perch2-value-now');
    const box = hbox('perch2-header');
    box.add_child(title);
    box.add_child(value);
    return {box, title, value};
}

/** A list that scrolls when the screen is too short for it. */
function scroller() {
    const list = vbox('perch2-list');
    const scroll = new St.ScrollView({style_class: 'perch2-scroll', overlay_scrollbars: true});
    scroll.set_policy(St.PolicyType.NEVER, St.PolicyType.AUTOMATIC);
    // 45 has only add_actor().
    if (scroll.set_child)
        scroll.set_child(list);
    else
        scroll.add_actor(list);
    return {scroll, list};
}

/** Hiding what holds the keyboard would drop it, so it goes to `fallback` first. */
function setShown(actor, shown, fallback) {
    const focus = global.stage.get_key_focus();
    if (!shown && focus && actor.contains(focus))
        fallback.grab_key_focus();
    actor.visible = shown;
}

/** Grows the pool to `count` rows and hides the rest. */
function fill(pool, list, count, build, fallback = null) {
    while (pool.length < count) {
        const row = build(pool.length);
        list.add_child(row.box);
        pool.push(row);
    }
    pool.forEach((row, i) => setShown(row.box, i < count, fallback));
    return pool.slice(0, count);
}

/** A title and its value on one line. */
function factRow() {
    const title = label('perch2-muted', '', {x_expand: true});
    const value = cut('perch2-fact-value');
    const box = hbox('perch2-fact');
    box.add_child(title);
    box.add_child(value);
    return {
        box,
        update(fact) {
            title.text = fact.title;
            value.text = fact.value;
            value.style_class = `perch2-fact-value${fact.level && fact.level !== 'normal' ? ` perch2-text-${fact.level}` : ''}`;
        },
    };
}

/** The part every card starts with. */
function frame(styleClass) {
    const head = header();
    const graph = sparkline();
    const legend = hbox('perch2-legend');
    const keys = [0, 1].map(index => {
        const dot = new St.Widget({style_class: 'perch2-key-dot', y_align: Clutter.ActorAlign.CENTER});
        const text = label('perch2-muted');
        const key = hbox('perch2-key');
        key.add_child(dot);
        key.add_child(text);
        legend.add_child(key);
        return {key, dot, text, index};
    });
    const box = vbox(styleClass);
    [head.box, graph, legend].forEach(child => box.add_child(child));
    return {
        box,
        update(model, panel) {
            head.title.text = model.title;
            head.value.text = model.value;
            const words = model.legend ?? [];
            legend.visible = words.length > 0;
            keys.forEach(({dot, text, index}) => {
                text.text = words[index] ?? '';
                dot.style_class = `perch2-key-dot perch2-key-${panel}-${index}`;
            });
        },
        draw(graphData) {
            // Also for the tests, which cannot see into a picture.
            graph.data = graph.perchGraph = graphData;
            graph.accessible_name = `${head.title.text} over the last five minutes`;
        },
    };
}

const SPOKEN = {
    stop: name => `Stop ${name}`,
    sure: name => `Press again to stop ${name}`,
    stopping: name => `Stopping ${name}`,
    stopped: name => `${name} stopped`,
    failed: name => `${name} was not stopped. Press to try again`,
};

/**
 * A row: a letter badge, the name, a number, and Stop or a lock. The network's has down and up
 * under the name, which leaves the name the width that two columns would take.
 */
function appRow(panel, scroll, press) {
    const letter = label('perch2-tile-letter', '', {x_align: Clutter.ActorAlign.CENTER, x_expand: true});
    const tile = new St.Bin({child: letter, y_align: Clutter.ActorAlign.CENTER});
    const name = cut('perch2-app-name', '', {x_expand: true});
    // A script is named `python3 file.py`. Cutting the end would leave two of them alike
    // beside their Stop.
    name.clutter_text.ellipsize = Pango.EllipsizeMode.MIDDLE;
    const value = label('perch2-strong');
    const split = panel === 'network' ? label('perch2-muted perch2-split') : null;
    const button = new St.Button({
        style_class: 'perch2-stop',
        can_focus: true,
        y_align: Clutter.ActorAlign.CENTER,
        label: 'Stop',
    });
    const lock = new St.Icon({style_class: 'perch2-lock', icon_name: 'changes-prevent-symbolic'});
    const action = hbox('perch2-action');
    for (const child of [button, lock]) {
        child.x_expand = true;
        child.x_align = Clutter.ActorAlign.END;
        action.add_child(child);
    }
    const box = hbox('perch2-row');
    box.add_child(tile);
    if (split) {
        const both = vbox('', {x_expand: true, y_align: Clutter.ActorAlign.CENTER});
        both.add_child(name);
        both.add_child(split);
        box.add_child(both);
    } else {
        box.add_child(name);
    }
    box.add_child(column('perch2-col-value', value, Clutter.ActorAlign.END));
    box.add_child(action);

    const row = {box, tile, letter, name, value, split, button, lock, data: null};
    button.connect('clicked', () => press(row.data.key, row.data.ids));
    button.connect('key-focus-in', () => ensureActorVisibleInScrollView(scroll, button));
    return row;
}

/**
 * CPU, memory, disk and network: the biggest apps with Stop. update() draws listModel(), and
 * healthModel() as `health` for the network.
 */
export function listCard(panel, press) {
    const main = frame('perch2-column perch2-list-column');

    const head = hbox('perch2-row perch2-head');
    if (panel === 'network') {
        head.add_child(label('perch2-heading', 'APP', {x_expand: true}));
        head.add_child(column('perch2-col-value', label('perch2-heading', 'TOTAL'), Clutter.ActorAlign.END));
        head.add_child(new St.Widget({style_class: 'perch2-action'}));
        main.box.add_child(head);
    }
    const {scroll, list} = scroller();
    const empty = label('perch2-row perch2-muted');
    main.box.add_child(scroll);
    main.box.add_child(empty);

    const actor = hbox(`perch2-card perch2-${panel}-card`, {can_focus: true});
    actor.add_child(main.box);

    let side = null;
    if (panel === 'network') {
        const heading = header();
        heading.title.text = 'Internet health';
        const scale = hbox('perch2-scale');
        const segments = ['good', 'fair', 'poor'].map(grade => {
            const text = label(`perch2-segment perch2-segment-${grade}`, grade[0].toUpperCase() + grade.slice(1), {x_expand: true});
            scale.add_child(text);
            return {text, grade};
        });
        const facts = vbox('perch2-facts');
        const box = vbox('perch2-column perch2-health-column');
        [heading.box, scale, facts].forEach(child => box.add_child(child));
        actor.add_child(box);
        const rows = [];
        side = health => {
            const {label: grade, segment} = health.grade;
            heading.value.text = grade;
            scale.accessible_name = `Internet health: ${grade}`;
            segments.forEach(({text, grade: name}, i) => {
                text.style_class = `perch2-segment perch2-segment-${name}${i === segment ? ' perch2-segment-on' : ''}`;
            });
            fill(rows, facts, health.facts.length, factRow).forEach((row, i) => row.update(health.facts[i]));
        };
    }

    const rows = [];
    let shown = [];
    return {
        actor,
        scroll,
        draw: main.draw,
        buttons: () => shown.filter(r => r.button.visible).map(r => r.button),
        /** The pointer or the keyboard is on a button, so rows must not move under it. */
        busy: () => shown.some(r => r.button.visible && (r.button.hover || r.button.has_key_focus())),
        update(model, health) {
            main.update(model, panel);
            actor.accessible_name = panel === 'network' ? 'Network and internet health' : model.title;
            empty.text = model.empty ?? '';
            empty.visible = model.empty !== null;
            shown = fill(rows, list, model.rows.length, () => appRow(panel, scroll, press), actor);
            shown.forEach((row, i) => {
                const data = model.rows[i];
                row.data = data;
                row.letter.text = data.letter;
                row.tile.style_class = `perch2-tile perch2-hue-${data.hue}`;
                row.name.text = data.name;
                row.value.text = data.value;
                if (row.split) {
                    row.split.text = data.split.text;
                    row.split.accessible_name = data.split.spoken;
                }
                const locked = data.state === 'locked';
                row.lock.visible = locked;
                row.lock.accessible_name = locked ? `${data.name} cannot be stopped: ${data.protected}` : '';
                setShown(row.button, !locked, actor);
                if (locked)
                    return;
                row.button.label = data.label;
                row.button.accessible_name = SPOKEN[data.state](data.name);
                row.button.style_class = `perch2-stop perch2-stop-${data.state}`;
            });
            side?.(health);
        },
    };
}

/** Temperature and battery: facts and nothing to press; draws detailModel(). */
export function detailCard(panel) {
    const main = frame('perch2-column');
    const {scroll, list} = scroller();
    const empty = label('perch2-row perch2-muted');
    main.box.add_child(scroll);
    main.box.add_child(empty);

    const actor = hbox(`perch2-card perch2-${panel}-card`, {can_focus: true});
    actor.add_child(main.box);

    const rows = [];
    return {
        actor,
        scroll,
        draw: main.draw,
        buttons: () => [],
        busy: () => false,
        update(model) {
            main.update(model, panel);
            actor.accessible_name = model.title;
            empty.text = model.empty ?? '';
            empty.visible = model.empty !== null;
            fill(rows, list, model.facts.length, factRow).forEach((row, i) => row.update(model.facts[i]));
        },
    };
}
