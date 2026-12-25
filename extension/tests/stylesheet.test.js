// The stylesheet serves two versions: 0.2's rules, then 0.1.0's for a shell that still runs
// 0.1.0's code after an upgrade. Run: gjs -m extension/tests/stylesheet.test.js
import GLib from 'gi://GLib';
import System from 'system';

const here = GLib.path_get_dirname(GLib.filename_from_uri(import.meta.url)[0]);
const read = path => new TextDecoder().decode(GLib.file_get_contents(`${here}/${path}`)[1]);
const shipped = read('../perch@perch.org/stylesheet.css');
const old = read('fixtures/stylesheet-0.1.0.css');

let failed = 0;
const check = (name, wrong) => {
    if (wrong.length) {
        failed++;
        print(`FAIL ${name}\n  ${wrong.join(', ')}`);
    }
};

// The class names in the selectors, leaving comments and the declarations out.
const classes = css => new Set(css.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\{[^}]*\}/g, ' ').match(/\.[A-Za-z_][\w-]*/g));

check('0.1.0\'s rules end the shipped stylesheet, unchanged', shipped.endsWith(old) ? [] : ['the end differs']);

const own = classes(shipped.slice(0, -old.length));
const theirs = classes(old);
check('no class of 0.2 is one of 0.1.0', [...own].filter(c => theirs.has(c)));
check('every class of 0.2 is perch2-', [...own].filter(c => !c.startsWith('.perch2-')));

// Classes the code gives its widgets, with or without a rule.
const code = ['extension.js', ...['cards', 'draw', 'indicator', 'popover', 'widgets'].map(n => `lib/${n}.js`)]
    .map(path => read(`../perch@perch.org/${path}`)).join('\n');
check('the code uses no class of 0.1.0\'s prefix', code.match(/perch-[\w$-]*/g) ?? []);

print(failed ? `stylesheet: ${failed} check(s) failed` : 'stylesheet: passed');
System.exit(failed ? 1 : 0);
