// Shared compression engine for DMS plugin components (launcher, widget, daemon).
// Pure orchestration: all I/O, process execution, notifications, and persistence
// are delegated to the host adapter object.

function createEngine(host) {
    // Busy state lives in the host's shared store (PluginGlobalVar), not in this
    // engine instance: launcher, widget and daemon all create separate engines.
    var localBusy = false;

    function isBusy() {
        // The host's shared store is the cross-surface guard, but a host adapter
        // that fails to read it must never disable this engine's own guard.
        return localBusy === true || (host.getBusy && host.getBusy() === true);
    }

    function setBusy(value) {
        localBusy = value === true;
        if (host.setBusy) {
            host.setBusy(localBusy);
        }
    }

    function getBinary() {
        return host.getSetting("bicBinary", "bic");
    }

    function runCompress(paths, targetBytes) {
        var binary = getBinary();
        var argv = [binary, "compress", "--target", String(targetBytes), "--json"];

        var policy = host.getSetting("policy", "auto");
        if (policy !== "auto") {
            argv.push("--policy", policy);
        }

        var allowLowerQuality = host.getSetting("allowLowerQuality", false);
        if (allowLowerQuality === true || allowLowerQuality === "true") {
            argv.push("--allow-lower-quality");
        }

        var outDir = host.getSetting("outDir", "");
        if (outDir !== null && outDir !== undefined && String(outDir) !== "") {
            argv.push("--out-dir", String(outDir));
        }

        argv.push("--");
        for (var i = 0; i < paths.length; i++) {
            argv.push(paths[i]);
        }

        host.run(argv, 120000, function (stdout, exitCode) {
            setBusy(false);
            if (host.setPending) {
                host.setPending(null);
            }

            var report = null;
            try {
                report = JSON.parse(String(stdout === null || stdout === undefined ? "" : stdout));
            } catch (e) {
                report = null;
            }

            if (host.onResult) {
                host.onResult(report, exitCode);
            }
        });
    }

    function probeNext(paths, targetBytes, index, accumulatedWarnings) {
        if (index >= paths.length) {
            if (accumulatedWarnings.length > 0) {
                setBusy(false);
                if (host.setPending) {
                    host.setPending({
                        paths: paths.slice(),
                        targetBytes: targetBytes,
                        warnings: accumulatedWarnings.slice()
                    });
                }
                var firstWarningText = host.parser && host.parser.warningText
                    ? host.parser.warningText(accumulatedWarnings[0])
                    : String(accumulatedWarnings[0]);
                if (host.notify) {
                    host.notify("Warnings found", firstWarningText, false);
                }
                if (host.openConfirmation) {
                    host.openConfirmation();
                }
            } else {
                runCompress(paths, targetBytes);
            }
            return;
        }

        var path = paths[index];
        var binary = getBinary();
        var argv = [binary, "probe", "--json", "--", path];

        host.run(argv, 15000, function (stdout, exitCode) {
            if (exitCode !== 0) {
                setBusy(false);
                if (host.notify) {
                    if (exitCode === 124) {
                        host.notify("Probe interrupted", "bic probe timed out after 15 seconds.", true);
                    } else {
                        host.notify("Probe failed", "bic could not probe this path (exit code " + String(exitCode) + ").", true);
                    }
                }
                return;
            }

            var probe = null;
            try {
                probe = JSON.parse(String(stdout === null || stdout === undefined ? "" : stdout));
            } catch (e) {
                probe = null;
            }

            if (!probe) {
                setBusy(false);
                if (host.notify) {
                    host.notify("Probe failed", "bic probe did not return a readable report.", true);
                }
                return;
            }

            if (probe.encrypted === true) {
                setBusy(false);
                if (host.notify) {
                    var encMsg = host.parser && host.parser.warningText
                        ? host.parser.warningText("encrypted")
                        : "This file is encrypted and cannot be compressed.";
                    host.notify("Compression refused", encMsg, true);
                }
                return;
            }

            var warnings = host.parser && host.parser.probeWarnings
                ? host.parser.probeWarnings(probe)
                : [];
            for (var w = 0; w < warnings.length; w++) {
                if (accumulatedWarnings.indexOf(warnings[w]) === -1) {
                    accumulatedWarnings.push(warnings[w]);
                }
            }

            probeNext(paths, targetBytes, index + 1, accumulatedWarnings);
        });
    }

    function start(paths, targetBytes) {
        if (isBusy()) {
            return false;
        }
        if (host.getPending && host.getPending() !== null) {
            return false;
        }
        if (!paths || paths.length === 0) {
            return false;
        }

        setBusy(true);
        probeNext(paths, targetBytes, 0, []);
        return true;
    }

    function confirm() {
        var pending = host.getPending ? host.getPending() : null;
        if (!pending) {
            return false;
        }
        if (host.setPending) {
            host.setPending(null);
        }
        setBusy(true);
        runCompress(pending.paths, pending.targetBytes);
        return true;
    }

    function cancel() {
        setBusy(false);
        if (host.setPending) {
            host.setPending(null);
        }
    }

    return {
        start: start,
        confirm: confirm,
        cancel: cancel
    };
}
