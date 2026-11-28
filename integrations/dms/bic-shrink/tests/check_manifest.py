import json
from pathlib import Path

root = Path(__file__).resolve().parent.parent
m = json.loads((root / "plugin.json").read_text())
assert m["id"] == "bicShrink", m
assert m["type"] == "composite", m
assert m["trigger"] == "!shrink", m
assert m["requires_dms"] == ">=2.1.0", m
assert "network" not in m["permissions"], m
assert set(m["permissions"]) == {"process", "settings_read", "settings_write"}, m
assert m["components"]["launcher"] == "./Launcher.qml", m
assert m["components"]["widget"] == "./BarWidget.qml", m
assert m["components"]["daemon"] == "./Daemon.qml", m

for field in ("settings", "startupCheck"):
    assert (root / m[field]).is_file(), (field, m[field])
for comp_name, comp_path in m["components"].items():
    assert (root / comp_path).is_file(), (comp_name, comp_path)

wrapper = root / "open-with.py"
assert wrapper.is_file(), wrapper
for name in ("bic-compress-500k.desktop", "bic-compress-1m.desktop", "bic-compress-2m.desktop"):
    text = (root / "desktop" / name).read_text()
    assert 'Exec="@PLUGIN_DIR@/open-with.py"' in text and "%F" in text, name
    assert "MimeType=" in text and "application/pdf" in text, name
    assert "Terminal=false" in text, name
installer = (root / "install.sh").read_text()
assert "bic-compress-500k.desktop" in installer, installer
print("manifest ok")
