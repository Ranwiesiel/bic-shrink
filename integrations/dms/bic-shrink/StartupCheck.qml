import QtQuick
import qs.Common

QtObject {
    function check(done) {
        Proc.runCommand("bicShrink.depCheck", ["bic", "--version"], function (stdout, exitCode) {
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
