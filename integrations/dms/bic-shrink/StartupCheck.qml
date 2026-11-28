import QtQuick
import qs.Common
import qs.Services

QtObject {
    function check(done) {
        var binary = SettingsData.getPluginSetting("bicShrink", "bicBinary", "bic");
        if (binary === null || binary === undefined || String(binary) === "")
            binary = "bic";
        Proc.runCommand("bicShrink.depCheck", [String(binary), "--version"], function (stdout, exitCode) {
            if (exitCode === 0) {
                done(null);
                return;
            }
            done({
                title: "bic is required",
                details: "Install bic and put it on PATH: cargo install --path <repo>/crates/bic-cli"
            });
        }, 0, 15000);
    }
}
