#!/usr/bin/env python3
import json
import subprocess
import sys

if len(sys.argv) < 3:
    print(f"Usage: {sys.argv[0]} <targetBytes> <path>...", file=sys.stderr)
    sys.exit(2)

target_bytes = sys.argv[1]
paths_json = json.dumps(sys.argv[2:])

proc = subprocess.run(
    ["dms", "ipc", "call", "bicShrinkDaemon", "compressFiles", paths_json, target_bytes],
    check=False,
    capture_output=True,
    text=True,
)

if proc.stdout:
    sys.stdout.write(proc.stdout)
if proc.stderr:
    sys.stderr.write(proc.stderr)

sys.exit(proc.returncode)
