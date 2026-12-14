import unittest
from pathlib import Path

ARCH_DIR = Path(__file__).resolve().parent.parent


class TestPkgbuild(unittest.TestCase):
    def test_pkgbuild_has_required_fields(self):
        pkgbuild = (ARCH_DIR / "PKGBUILD").read_text(encoding="utf-8")
        self.assertIn("pkgver=1.0.0", pkgbuild)
        self.assertIn("pkgbase=built-in-compress", pkgbuild)
        self.assertIn("package_built-in-compress()", pkgbuild)
        self.assertIn("package_built-in-compress-nautilus()", pkgbuild)
        self.assertIn("ghostscript", pkgbuild)
        # optdepends must mention ghostscript
        self.assertIn("optdepends", pkgbuild)
        # depends must contain gcc-libs
        self.assertIn("gcc-libs", pkgbuild)
        self.assertIn("depends", pkgbuild)
        self.assertIn("nasm", pkgbuild)
        self.assertIn("cmake", pkgbuild)
        self.assertIn("makedepends", pkgbuild)
        self.assertIn("install -Dm755 target/release/bic", pkgbuild)

    def test_metainfo_has_required_fields(self):
        metainfo = (
            ARCH_DIR / "io.github.ranwiesiel.BuiltInCompress.metainfo.xml"
        ).read_text(encoding="utf-8")
        self.assertIn("<id>io.github.ranwiesiel.BuiltInCompress</id>", metainfo)
        self.assertIn('<release version="1.0.0"', metainfo)


if __name__ == "__main__":
    unittest.main()
