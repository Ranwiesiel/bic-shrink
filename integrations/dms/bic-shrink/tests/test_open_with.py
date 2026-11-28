#!/usr/bin/env python3
"""Check that the Open With wrapper forwards paths as one JSON argv payload."""

import json
import os
import runpy
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
WRAPPER = ROOT / "open-with.py"

STUB_SOURCE = (
    "import json, os, sys\n"
    "with open(os.environ['DMS_STUB_LOG'], 'w', encoding='utf-8') as f:\n"
    "    json.dump(sys.argv[1:], f, ensure_ascii=False)\n"
)


class OpenWithArgv(unittest.TestCase):
    """The wrapper must build an argv list, never a shell string."""

    def test_wrapper_builds_one_json_argument(self):
        paths = ["/home/My Docs/扫描 📄.pdf", "/tmp/a:b.jpg"]
        with mock.patch.object(subprocess, "run") as run:
            run.return_value = subprocess.CompletedProcess([], 0, "", "")
            original = sys.argv
            sys.argv = [str(WRAPPER), "512000", *paths]
            try:
                with self.assertRaises(SystemExit):
                    runpy.run_path(str(WRAPPER), run_name="__main__")
            finally:
                sys.argv = original
        argv = run.call_args.args[0]
        self.assertEqual(
            argv,
            [
                "dms",
                "ipc",
                "call",
                "bicShrinkDaemon",
                "compressFiles",
                json.dumps(paths),
                "512000",
            ],
        )
        self.assertNotIn("shell", run.call_args.kwargs)


@unittest.skipIf(os.name == "nt", "POSIX stub executable required")
class OpenWithForwarding(unittest.TestCase):
    """End-to-end check that a stubbed `dms` receives the payload intact."""

    def run_wrapper(self, paths):
        with tempfile.TemporaryDirectory() as td:
            bindir = Path(td)
            log = bindir / "argv.json"
            stub = bindir / "dms"
            stub.write_text("#!/usr/bin/env python3\n" + STUB_SOURCE, encoding="utf-8")
            stub.chmod(stub.stat().st_mode | stat.S_IXUSR)
            env = dict(os.environ)
            env["PATH"] = str(bindir) + os.pathsep + env.get("PATH", "")
            env["DMS_STUB_LOG"] = str(log)
            proc = subprocess.run(
                [sys.executable, str(WRAPPER), "512000", *paths],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            return json.loads(log.read_text(encoding="utf-8"))

    def test_paths_survive_spaces_unicode_and_colons(self):
        paths = ["/home/My Docs/扫描 📄.pdf", "/tmp/a:b.jpg", "/tmp/plain.png"]
        self.assertEqual(
            self.run_wrapper(paths),
            [
                "ipc",
                "call",
                "bicShrinkDaemon",
                "compressFiles",
                json.dumps(paths),
                "512000",
            ],
        )

    def test_shell_metacharacters_are_not_interpreted(self):
        payload = "/tmp/$(touch pwned)"
        self.assertFalse(Path("pwned").exists())
        self.assertEqual(json.loads(self.run_wrapper([payload])[4]), [payload])


if __name__ == "__main__":
    unittest.main()
