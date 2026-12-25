// The small cairo pictures. Coordinates are in the units of the mockup's SVGs;
// each one is scaled to the surface, which also covers HiDPI. Neutral colours come
// from the CSS `color` in effect, so they follow the panel and the light or dark card.
import Cairo from 'cairo';
import Clutter from 'gi://Clutter';
import St from 'gi://St';

const TRACK_ALPHA = 0.22;

function rgba(hex, alpha = 1) {
    const n = parseInt(hex.slice(1), 16);
    return [(n >> 16 & 255) / 255, (n >> 8 & 255) / 255, (n & 255) / 255, alpha];
}

const channels = ({red, green, blue, alpha}) => [red / 255, green / 255, blue / 255, alpha / 255];

// What a picture is drawn from, to the hundredth: finer than a pixel of any meter.
const drawn = data => JSON.stringify(data, (name, v) => typeof v === 'number' ? Math.round(v * 100) / 100 : v);

/**
 * A DrawingArea whose size comes from its CSS class. `area.data = …` repaints it if the picture
 * would differ: a repaint costs a frame, and most readings leave most pictures as they are.
 * Without a view box, paint() works in logical pixels.
 */
export function canvas(styleClass, viewWidth, viewHeight, paint, data = null) {
    const area = new St.DrawingArea({style_class: styleClass, y_align: Clutter.ActorAlign.CENTER});
    let current = data;
    let shown = drawn(data);
    Object.defineProperty(area, 'data', {
        set(value) {
            current = value;
            const next = drawn(value);
            if (next === shown)
                return;
            shown = next;
            area.queue_repaint();
        },
    });
    area.connect('repaint', () => {
        const cr = area.get_context();
        const [width, height] = area.get_surface_size();
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        cr.scale(viewWidth ? width / viewWidth : scale, viewHeight ? height / viewHeight : scale);
        cr.setLineCap(Cairo.LineCap.ROUND);
        cr.setLineJoin(Cairo.LineJoin.ROUND);
        paint(cr, current, channels(area.get_theme_node().get_foreground_color()), [width / scale, height / scale]);
        cr.$dispose();
    });
    return area;
}

function roundedRect(cr, x, y, w, h, r) {
    const radius = Math.min(r, w / 2, h / 2);
    cr.newSubPath();
    cr.arc(x + w - radius, y + radius, radius, -Math.PI / 2, 0);
    cr.arc(x + w - radius, y + h - radius, radius, 0, Math.PI / 2);
    cr.arc(x + radius, y + h - radius, radius, Math.PI / 2, Math.PI);
    cr.arc(x + radius, y + radius, radius, Math.PI, 3 * Math.PI / 2);
    cr.closePath();
}

function polyline(cr, points) {
    cr.moveTo(points[0], points[1]);
    for (let i = 2; i < points.length; i += 2)
        cr.lineTo(points[i], points[i + 1]);
    cr.stroke();
}

const track = (cr, [r, g, b]) => cr.setSourceRGBA(r, g, b, TRACK_ALPHA);

export function paintRing(cr, meter, fg) {
    cr.setLineWidth(2.4);
    track(cr, fg);
    cr.arc(7, 7, 5, 0, 2 * Math.PI);
    cr.stroke();
    if (!meter?.color || !(meter.fraction > 0))
        return;
    cr.setSourceRGBA(...rgba(meter.color));
    cr.arc(7, 7, 5, -Math.PI / 2, -Math.PI / 2 + 2 * Math.PI * Math.min(1, meter.fraction));
    cr.stroke();
}

export function paintBar(cr, meter, fg) {
    track(cr, fg);
    roundedRect(cr, 0, 0, 5, 14, 2);
    cr.fill();
    if (!(meter?.fraction > 0))
        return;
    const height = Math.max(2, 14 * Math.min(1, meter.fraction));
    cr.setSourceRGBA(...rgba(meter.color));
    roundedRect(cr, 0, 14 - height, 5, height, 2);
    cr.fill();
}

export function paintGraph(cr, meter, fg) {
    const values = meter?.points ?? [];
    const y = v => 12 - 10 * Math.min(1, Math.max(0, v));
    cr.setLineWidth(1.5);
    if (values.length < 2) {
        track(cr, fg);
        polyline(cr, [1, 12, 29, 12]);
        return;
    }
    cr.setSourceRGBA(...rgba(meter.color));
    polyline(cr, values.flatMap((v, i) => [29 - 4 * (values.length - 1 - i), y(v)]));
}

const ICONS = {
    cpu: {width: 1.4, rect: [4, 4, 8, 8, 1.5], lines: [
        [6.5, 1.8, 6.5, 4], [9.5, 1.8, 9.5, 4], [6.5, 12, 6.5, 14.2], [9.5, 12, 9.5, 14.2],
        [1.8, 6.5, 4, 6.5], [1.8, 9.5, 4, 9.5], [12, 6.5, 14.2, 6.5], [12, 9.5, 14.2, 9.5]]},
    ram: {width: 1.4, rect: [1.5, 4.5, 13, 6, 1.2], lines: [
        [4, 10.5, 4, 12.5], [7, 10.5, 7, 12.5], [10, 10.5, 10, 12.5], [12.5, 10.5, 12.5, 12.5],
        [4.5, 7.5, 5.5, 7.5], [7.5, 7.5, 8.5, 7.5], [10.5, 7.5, 11.5, 7.5]]},
    swap: {width: 1.4, lines: [
        [2.5, 5, 13.5, 5], [10.5, 2, 13.5, 5, 10.5, 8], [13.5, 11, 2.5, 11], [5.5, 8, 2.5, 11, 5.5, 14]]},
    disk: {width: 1.4, lines: [
        [5, 13.5, 5, 2.5], [2, 5.5, 5, 2.5, 8, 5.5], [11, 2.5, 11, 13.5], [8, 10.5, 11, 13.5, 14, 10.5]]},
    temperature: {width: 1.4, circle: [8, 11.5, 3], lines: [[6.2, 9.1, 6.2, 3.2, 8, 1.6, 9.8, 3.2, 9.8, 9.1], [8, 6, 8, 11]]},
    battery: {width: 1.4, rect: [1.5, 4.5, 11.5, 7, 1.5], lines: [[14.8, 6.8, 14.8, 9.2], [4, 7, 4, 9], [6.5, 7, 6.5, 9], [9, 7, 9, 9]]},
    charging: {width: 1.4, rect: [1.5, 4.5, 11.5, 7, 1.5], lines: [[14.8, 6.8, 14.8, 9.2], [8.3, 5.5, 5.3, 8.5, 9.2, 7.6, 6.2, 10.6]]},
    cup: {width: 1.4, lines: [[3, 6, 3, 10.5, 5, 13, 9, 13, 11, 10.5, 11, 6, 3, 6], [11, 7, 13.5, 7.5, 13.5, 9, 11, 10], [5.5, 1.8, 5.5, 3.8], [8.5, 1.8, 8.5, 3.8]]},
    // Perch's own, as in org.perch.Perch-symbolic: a bird's head over its perch.
    perch: {alpha: 1, disc: [8, 6, 3.5], slab: [3, 11.5, 10, 2, 1]},
    down: {width: 2, alpha: 0.85, lines: [[8, 2.5, 8, 13.5], [3.5, 9, 8, 13.5, 12.5, 9]]},
    up: {width: 2, alpha: 0.85, lines: [[8, 13.5, 8, 2.5], [3.5, 7, 8, 2.5, 12.5, 7]]},
};

/** `data` is the icon's name, so it can be changed: the battery's does while charging. */
export function icon(name, styleClass = 'perch2-icon') {
    return canvas(styleClass, 16, 16, (cr, current, [r, g, b]) => {
        const {width, rect, circle, disc, slab, lines = [], alpha = 0.8} = ICONS[current];
        cr.setSourceRGBA(r, g, b, alpha);
        if (disc) {
            cr.arc(...disc, 0, 2 * Math.PI);
            cr.fill();
        }
        if (slab) {
            roundedRect(cr, ...slab);
            cr.fill();
        }
        if (width)
            cr.setLineWidth(width);
        if (rect) {
            roundedRect(cr, ...rect);
            cr.stroke();
        }
        if (circle) {
            cr.newSubPath();
            cr.arc(...circle, 0, 2 * Math.PI);
            cr.stroke();
        }
        lines.forEach(line => polyline(cr, line));
    }, name);
}

/**
 * The graph of a hover panel: `data` is a graphModel(). Drawn in logical pixels, as its width
 * is the panel's. The first line is filled, and nothing is drawn where nothing was recorded.
 */
export function sparkline() {
    const area = canvas('perch2-spark', null, null, (cr, graph, fg, [w, h]) => {
        cr.setLineWidth(1);
        track(cr, fg);
        polyline(cr, [0, h - 0.5, w, h - 0.5]);
        (graph?.lines ?? []).forEach(({values, color}, index) => {
            const x = i => i / (values.length - 1) * w;
            const y = v => h - 1 - Math.min(1, Math.max(0, v / graph.max)) * (h - 3);
            // Runs of recorded values, each drawn on its own.
            const runs = [[]];
            values.forEach((v, i) => v === null ? runs.push([]) : runs.at(-1).push(x(i), y(v)));
            cr.setLineWidth(1.5);
            for (const run of runs.filter(r => r.length >= 4)) {
                cr.setSourceRGBA(...rgba(color));
                polyline(cr, run);
                if (index > 0)
                    continue;
                cr.setSourceRGBA(...rgba(color, 0.2));
                cr.moveTo(run[0], h);
                for (let i = 0; i < run.length; i += 2)
                    cr.lineTo(run[i], run[i + 1]);
                cr.lineTo(run.at(-2), h);
                cr.closePath();
                cr.fill();
            }
        });
    });
    area.x_expand = true;
    return area;
}
