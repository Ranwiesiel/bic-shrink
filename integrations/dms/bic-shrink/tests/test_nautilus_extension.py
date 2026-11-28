import importlib.util
import sys
import tempfile
import types
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class FakeMenuItem:
    def __init__(self, name, label):
        self.name = name
        self.label = label
        self.submenu = None
        self.handlers = []

    def set_submenu(self, menu):
        self.submenu = menu

    def connect(self, signal, callback, *args):
        self.handlers.append((signal, callback, args))

    def activate(self):
        for signal, callback, args in self.handlers:
            if signal == "activate":
                callback(self, *args)


class FakeMenu:
    def __init__(self):
        self.items = []

    def append_item(self, item):
        self.items.append(item)


def original_subprocess_new(cls, argv, flags):
    cls.calls.append(argv)
    return object()


class FakeSubprocess:
    calls = []
    new = classmethod(original_subprocess_new)


class FakeSubprocessFlags:
    DETACHED = 1


class FakeFile:
    def __init__(self, path, mime, is_dir=False, scheme="file"):
        self.path = path
        self.mime = mime
        self.dir = is_dir
        self.scheme = scheme

    def get_uri_scheme(self):
        return self.scheme

    def is_directory(self):
        return self.dir

    def get_location(self):
        return self

    def get_path(self):
        return self.path

    def get_mime_type(self):
        return self.mime


def fake_file(path, mime, is_dir=False, scheme="file"):
    return FakeFile(path, mime, is_dir, scheme)


class TestNautilusExtension(unittest.TestCase):
    def setUp(self):
        FakeSubprocess.calls = []
        FakeSubprocess.new = classmethod(original_subprocess_new)
        repository = types.ModuleType("gi.repository")
        repository.Nautilus = types.SimpleNamespace(
            MenuProvider=type("MenuProvider", (), {}),
            Menu=FakeMenu,
            MenuItem=FakeMenuItem,
        )
        repository.Gio = types.SimpleNamespace(
            Subprocess=FakeSubprocess,
            SubprocessFlags=FakeSubprocessFlags,
        )
        repository.GObject = types.SimpleNamespace(GObject=type("GObject", (), {}))
        gi = types.ModuleType("gi")
        gi.repository = repository
        sys.modules["gi"] = gi
        sys.modules["gi.repository"] = repository

        source = (ROOT / "nautilus" / "bic_compress.py").read_text()
        source = source.replace("@WRAPPER@", "/opt/bic/open-with.py")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "bic_compress.py"
            path.write_text(source)
            spec = importlib.util.spec_from_file_location("bic_compress_test", path)
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
        self.ext = module.BicCompressExtension()

    def test_menu_has_three_targets(self):
        items = self.ext.get_file_items([fake_file("/tmp/a.pdf", "application/pdf")])
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0].label, "Compress with Built-in")
        self.assertEqual(
            [item.label for item in items[0].submenu.items],
            ["To 500 KB", "To 1 MB", "To 2 MB"],
        )

    def test_rejects_unsupported_and_directories(self):
        self.assertEqual(
            self.ext.get_file_items([fake_file("/tmp", "inode/directory", is_dir=True)]),
            (),
        )
        self.assertEqual(
            self.ext.get_file_items([fake_file("/tmp/a.txt", "text/plain")]), ()
        )
        self.assertEqual(
            self.ext.get_file_items(
                [fake_file("/tmp/a.pdf", "application/pdf", scheme="nfs")]
            ),
            (),
        )

    def test_activate_passes_paths_as_argv(self):
        files = [
            fake_file("/tmp/a b-📄.pdf", "application/pdf"),
            fake_file("/tmp/c:d.png", "image/png"),
        ]
        menu = self.ext.get_file_items(files)[0]
        menu.submenu.items[0].activate()
        self.assertEqual(
            FakeSubprocess.calls,
            [
                [
                    "/opt/bic/open-with.py",
                    "512000",
                    "/tmp/a b-📄.pdf",
                    "/tmp/c:d.png",
                ]
            ],
        )

    def test_window_argument_is_ignored(self):
        files = [fake_file("/tmp/a.pdf", "application/pdf")]
        self.assertEqual(len(self.ext.get_file_items("window", files)), 1)

    def test_spawn_failure_does_not_escape_into_nautilus(self):
        def boom(argv, flags):
            raise RuntimeError("spawn failed")

        FakeSubprocess.new = staticmethod(boom)
        files = [fake_file("/tmp/a.pdf", "application/pdf")]
        menu = self.ext.get_file_items(files)[0]
        # An unhandled exception here would crash the Nautilus extension host.
        menu.submenu.items[0].activate()


if __name__ == "__main__":
    unittest.main()
