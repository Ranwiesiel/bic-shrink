import ast
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class TestInstaller(unittest.TestCase):
    def test_dolphin_service_menu_is_registered_with_absolute_wrapper(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            env = dict(
                os.environ,
                XDG_CONFIG_HOME=(base / "config").as_posix(),
                XDG_DATA_HOME=(base / "data").as_posix(),
            )
            result = subprocess.run(
                ["bash", str(ROOT / "install.sh")],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)

            service = base / "data" / "kio" / "servicemenus" / "bic-compress.desktop"
            text = service.read_text()
            self.assertIn("X-KDE-Submenu=Compress with Built-in", text)
            wrapper = (
                base / "config" / "dms" / "plugins" / "bicShrink" / "open-with.py"
            ).as_posix()
            self.assertIn(f'Exec="{wrapper}" 512000 %F', text)
            for label in ("To 500 KB", "To 1 MB", "To 2 MB"):
                self.assertIn(f"Name={label}", text)

    def test_nautilus_extension_is_registered_with_absolute_wrapper(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            env = dict(
                os.environ,
                XDG_CONFIG_HOME=(base / "config").as_posix(),
                XDG_DATA_HOME=(base / "data").as_posix(),
            )
            result = subprocess.run(
                ["bash", str(ROOT / "install.sh")],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)

            extension = base / "data" / "nautilus-python" / "extensions" / "bic_compress.py"
            text = extension.read_text()
            wrapper = (
                base / "config" / "dms" / "plugins" / "bicShrink" / "open-with.py"
            ).as_posix()
            self.assertIn(f'WRAPPER = "{wrapper}"', text)
            self.assertNotIn("@WRAPPER@", text)

    def test_paths_with_spaces_and_metacharacters_are_escaped(self):
        # Windows filenames cannot contain " or \, so only include those on POSIX.
        special = "a #b & c" + ('"d\\e' if os.name != "nt" else "")
        with tempfile.TemporaryDirectory() as td:
            base = Path(td).as_posix() + "/" + special
            Path(base).mkdir()
            env = dict(
                os.environ,
                XDG_CONFIG_HOME=base + "/config",
                XDG_DATA_HOME=base + "/data",
            )
            result = subprocess.run(
                ["bash", str(ROOT / "install.sh")],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)

            wrapper = (
                Path(base)
                / "config"
                / "dms"
                / "plugins"
                / "bicShrink"
                / "open-with.py"
            ).as_posix()
            expected = wrapper.replace("\\", "\\\\").replace('"', '\\"')

            service = (
                Path(base) / "data" / "kio" / "servicemenus" / "bic-compress.desktop"
            ).read_text()
            self.assertIn(f'Exec="{expected}" 512000 %F', service)

            extension = (
                Path(base) / "data" / "nautilus-python" / "extensions" / "bic_compress.py"
            ).read_text()
            literal = extension.split("WRAPPER = ", 1)[1].split("\n", 1)[0]
            self.assertEqual(ast.literal_eval(literal), wrapper)


if __name__ == "__main__":
    unittest.main()
