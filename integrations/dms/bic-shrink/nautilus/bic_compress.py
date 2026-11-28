import sys

from gi.repository import Gio, GObject, Nautilus

WRAPPER = "@WRAPPER@"
SUPPORTED = {
    "application/pdf",
    "image/jpeg",
    "image/png",
    "image/webp",
}
TARGETS = (
    ("To 500 KB", 512000, "To500k"),
    ("To 1 MB", 1048576, "To1m"),
    ("To 2 MB", 2097152, "To2m"),
)


class BicCompressExtension(GObject.GObject, Nautilus.MenuProvider):
    """Right-click submenu that compresses selected files with the local bic CLI."""

    def get_file_items(self, *args):
        # Nautilus 4.x passes only files; 3.x passes (window, files).
        files = args[-1] if args else []
        paths = []
        for item in files:
            if item.get_uri_scheme() != "file" or item.is_directory():
                return ()
            if item.get_mime_type() not in SUPPORTED:
                return ()
            path = item.get_location().get_path()
            if not path:
                return ()
            paths.append(path)
        if not paths:
            return ()

        root = Nautilus.MenuItem(
            name="BicCompress::Menu",
            label="Compress with Built-in",
        )
        submenu = Nautilus.Menu()
        root.set_submenu(submenu)
        for label, target_bytes, key in TARGETS:
            child = Nautilus.MenuItem(name=f"BicCompress::{key}", label=label)
            child.connect("activate", self._on_activate, target_bytes, list(paths))
            submenu.append_item(child)
        return (root,)

    def _on_activate(self, _item, target_bytes, paths):
        try:
            Gio.Subprocess.new(
                [WRAPPER, str(target_bytes)] + paths,
                Gio.SubprocessFlags.DETACHED,
            )
        except Exception as exc:
            # A missing wrapper or a Gio spawn error must not propagate into
            # Nautilus's main loop and take the extension down.
            print(f"bicShrink: failed to launch compressor: {exc}", file=sys.stderr)
