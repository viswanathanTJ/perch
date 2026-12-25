import Gio from 'gi://Gio';
import Shell from 'gi://Shell';

const APP_ID = 'org.perch.Perch';

/** Opens or raises the Perch window. */
export function launchPerch() {
    const app = Shell.AppSystem.get_default().lookup_app(`${APP_ID}.desktop`);
    if (app) {
        app.activate();
        return;
    }
    try {
        Gio.Subprocess.new(['perch'], Gio.SubprocessFlags.NONE);
    } catch (e) {
        console.warn(`Perch: cannot open the window: ${e.message}`);
    }
}
