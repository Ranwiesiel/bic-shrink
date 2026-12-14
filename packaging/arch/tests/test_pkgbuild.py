import re
import unittest
from pathlib import Path

ARCH_DIR = Path(__file__).resolve().parent.parent


def _extract_array(text: str, name: str) -> str:
    """Return the raw body of a bash array assignment like name=('a' 'b')."""
    m = re.search(rf"(?m)^\s*{re.escape(name)}=\(([^)]*)\)", text)
    assert m, f"{name}=(...) array not found"
    return m.group(1)


class TestPkgbuild(unittest.TestCase):
    def test_pkgbuild_has_required_fields(self):
        pkgbuild = (ARCH_DIR / "PKGBUILD").read_text(encoding="utf-8")
        self.assertIn("pkgver=1.0.0", pkgbuild)
        self.assertIn("pkgbase=built-in-compress", pkgbuild)
        self.assertIn("package_built-in-compress()", pkgbuild)
        self.assertIn("package_built-in-compress-nautilus()", pkgbuild)

        # Assert actual array membership (not just word presence anywhere).
        depends = _extract_array(pkgbuild, "depends")
        for dep in (
            "gcc-libs",
            "fontconfig",
            "freetype2",
            "libxkbcommon",
            "libx11",
            "libxcursor",
            "libxi",
            "libxrandr",
            "python",
        ):
            self.assertIn(f"'{dep}'", depends, f"{dep} must be in depends=()")

        optdepends = _extract_array(pkgbuild, "optdepends")
        self.assertIn("'ghostscript:", optdepends)

        makedepends = _extract_array(pkgbuild, "makedepends")
        for dep in ("cargo", "rust", "nasm", "cmake"):
            self.assertIn(f"'{dep}'", makedepends, f"{dep} must be in makedepends=()")

        self.assertIn("install -Dm755 target/release/bic", pkgbuild)
        self.assertIn("install -Dm644 packaging/arch/built-in-compress.svg", pkgbuild)

    def test_metainfo_has_required_fields(self):
        metainfo = (
            ARCH_DIR / "io.github.ranwiesiel.BuiltInCompress.metainfo.xml"
        ).read_text(encoding="utf-8")
        self.assertIn("<id>io.github.ranwiesiel.BuiltInCompress</id>", metainfo)
        self.assertIn('<release version="1.0.0"', metainfo)

    def test_desktop_and_icon(self):
        desktop = (ARCH_DIR / "built-in-compress.desktop").read_text(encoding="utf-8")
        self.assertIn("Icon=built-in-compress", desktop)
        self.assertNotIn("StartupWMClass", desktop)
        icon = ARCH_DIR / "built-in-compress.svg"
        self.assertTrue(icon.exists(), "SVG icon must exist")
        icon_text = icon.read_text(encoding="utf-8")
        self.assertIn("<svg", icon_text)


if __name__ == "__main__":
    unittest.main()
