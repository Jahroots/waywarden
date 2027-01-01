// What GNOME does not offer to other programs: the focused window, and text in any keyboard layout.
// src/gnome.rs is the other side.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import IBus from 'gi://IBus';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const INTERFACE = `<node><interface name="org.waywarden.Shell">
  <method name="ActiveWindow"><arg type="s" direction="out"/></method>
  <method name="Insert">
    <arg name="window" type="s"/><arg name="text" type="s"/><arg name="only_password" type="b"/>
    <arg name="error" type="s" direction="out"/>
  </method>
  <method name="Tab"><arg name="window" type="s"/><arg name="error" type="s" direction="out"/></method>
</interface></node>`;

export default class WaywardenExtension extends Extension {
    enable() {
        const seat = global.stage.context.get_backend().get_default_seat();
        this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._dbus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._dbus.export(Gio.DBus.session, '/org/waywarden/Shell');
    }

    disable() {
        this._dbus.unexport();
        this._dbus = null;
        this._keyboard = null;
    }

    // JSON, null when no window has the focus.
    ActiveWindow() {
        const w = global.display.focus_window;
        return JSON.stringify(w && {
            id: String(w.get_id()), pid: w.get_pid(), app: w.get_wm_class() ?? '', title: w.get_title() ?? '',
        });
    }

    // Checked here, right before acting: the focus can move at any time. Empty when all is well.
    _error(window) {
        const w = global.display.focus_window;
        return w && String(w.get_id()) === window ? '' : 'the window changed: nothing more was typed';
    }

    Insert(window, text, onlyPassword) {
        const error = this._error(window);
        if (error)
            return error;
        // As GNOME's on-screen keyboard does. Simulated keys give wrong characters in some layouts.
        if (!Main.inputMethod.currentFocus)
            return 'no text field has the cursor, or this app does not take text from GNOME';
        // Undefined if GNOME ever renames it: then the field stays unchecked, as on other desktops.
        const purpose = Main.inputMethod._purpose;
        if (onlyPassword && purpose !== undefined && purpose !== IBus.InputPurpose.PASSWORD)
            return 'the next field is not a password field: the password was not typed';
        Main.inputMethod.commit(text);
        return '';
    }

    Tab(window) {
        const error = this._error(window);
        if (!error) {
            for (const state of [Clutter.KeyState.PRESSED, Clutter.KeyState.RELEASED])
                this._keyboard.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Tab, state);
        }
        return error;
    }
}
