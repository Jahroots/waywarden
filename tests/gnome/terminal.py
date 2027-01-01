# A terminal as GNOME's own are made (GTK 4 and VTE)
import gi, sys; gi.require_version('Gtk','4.0'); gi.require_version('Vte','3.91')
from gi.repository import Gtk, Vte, GLib
def go(app):
    w = Gtk.ApplicationWindow(application=app, title='terminal'); t = Vte.Terminal(); w.set_child(t); w.present(); t.grab_focus()
    t.spawn_async(Vte.PtyFlags.DEFAULT, None, sys.argv[1:], None, 0, None, None, -1, None, None)
a = Gtk.Application(application_id='org.gnome.Console'); a.connect('activate', go); a.run([])
