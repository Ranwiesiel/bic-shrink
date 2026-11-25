import json
from pathlib import Path

root = Path(__file__).resolve().parent.parent
m = json.loads((root / "plugin.json").read_text())
assert m["id"] == "bicShrink", m
assert m["type"] == "launcher", m
assert m["trigger"] == "!shrink", m
assert m["requires_dms"] == ">=2.1.0", m
assert "network" not in m["permissions"], m
assert set(m["permissions"]) == {"process", "settings_read", "settings_write"}, m
for field in ("component", "settings", "startupCheck"):
    assert (root / m[field]).is_file(), (field, m[field])
print("manifest ok")
