pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import qs.Common
import qs.Services
import qs.Widgets
import "engine.js" as Engine
import "parser.js" as Parser

QtObject {
    id: root

    property var pluginService: null
    property string pluginId: "bicShrink"
    property var lastResult: null
    property var homeDir: ""
    property bool homeLoaded: false

    property string bicBinary: "bic"
    property string outDir: ""
    property string lastCustomTarget: "1 MB"
    property string policy: "auto"
    property bool allowLowerQuality: false

    property var confirmedWarnings: []

    signal itemsChanged

    // Read shared state directly: a PluginGlobalVar in this surface has no visual
    // parent, so it cannot resolve the plugin id and never observes writes from
    // the widget or daemon surfaces.
    function pendingWarningValue() {
        return PluginService.getGlobalVar(root.pluginId, "pendingWarning", null);
    }

    function compressBusyValue() {
        return PluginService.getGlobalVar(root.pluginId, "compressBusy", false) === true;
    }

    readonly property var engine: Engine.createEngine({
        pluginId: root.pluginId,
        parser: Parser,
        run: function (argv, timeoutMs, callback) {
            Proc.runCommand(null, argv, callback, 0, timeoutMs, root);
        },
        notify: function (title, message, isError) {
            if (isError) {
                ToastService.showError(title, message);
            } else {
                ToastService.showInfo(title, message);
            }
        },
        getSetting: function (key, defaultValue) {
            if (key === "bicBinary")
                return root.bicBinary;
            if (key === "outDir")
                return root.outDir;
            if (key === "lastCustomTarget")
                return root.lastCustomTarget;
            if (key === "policy")
                return root.policy;
            if (key === "allowLowerQuality")
                return root.allowLowerQuality;
            if (root.pluginService) {
                var val = root.pluginService.loadPluginData(root.pluginId, key, defaultValue);
                return val !== null && val !== undefined ? val : defaultValue;
            }
            return defaultValue;
        },
        getPending: function () {
            return root.pendingWarningValue();
        },
        setPending: function (val) {
            PluginService.setGlobalVar(root.pluginId, "pendingWarning", val);
            root.itemsChanged();
            root.requestUpdate();
        },
        getBusy: function () {
            return root.compressBusyValue();
        },
        setBusy: function (val) {
            PluginService.setGlobalVar(root.pluginId, "compressBusy", val === true);
        },
        onResult: function (report, exitCode) {
            if (exitCode === 124) {
                root.confirmedWarnings = [];
                var timeoutLine = Parser.formatReport({}, 124);
                ToastService.showError(timeoutLine.title, timeoutLine.message);
                return;
            }

            if (!report || !report.files || report.files.length === 0) {
                root.confirmedWarnings = [];
                if (exitCode === 2 || exitCode === 3 || exitCode === 4) {
                    var codeLine = Parser.formatReport({}, exitCode);
                    ToastService.showError(codeLine.title, codeLine.message);
                } else {
                    ToastService.showError("Compression interrupted", "The compression process did not finish (exit code " + String(exitCode) + ").");
                }
                return;
            }

            var file = report.files[0];
            var line = Parser.formatReport(report, exitCode);
            var warnings = root.unconfirmedWarnings(Parser.reportWarnings(report));
            var message = line.message;
            var outputs = [];
            for (var f = 0; f < report.files.length; f++) {
                var out = report.files[f] ? report.files[f].output : null;
                if (out !== null && out !== undefined && String(out) !== "")
                    outputs.push(String(out));
            }

            if (outputs.length > 0)
                message += " → " + outputs.join(", ");
            if (warnings.length > 0)
                message += " " + root.warningSummary(warnings);

            root.lastResult = {
                output: outputs.length > 0 ? outputs[0] : "",
                outputs: outputs,
                input: file.input === null || file.input === undefined ? "" : String(file.input),
                reached: file.reached === true,
                outBytes: typeof file.out_bytes === "number" ? file.out_bytes : 0
            };
            root.confirmedWarnings = [];
            root.itemsChanged();
            root.requestUpdate();

            if (exitCode === 2 || exitCode === 3 || exitCode === 4)
                ToastService.showError(line.title, message);
            else
                ToastService.showInfo(line.title, message);
        },
        openConfirmation: function () {
            root.itemsChanged();
            root.requestUpdate();
            Quickshell.execDetached(["dms", "ipc", "call", "launcher", "openQuery", "!shrink continue"]);
        }
    })

    Component.onCompleted: {
        loadSettings();
        loadHome();
    }

    property Connections settingsConnections: Connections {
        target: root.pluginService
        ignoreUnknownSignals: true

        function onPluginDataChanged(changedPluginId) {
            if (changedPluginId && changedPluginId !== root.pluginId)
                return;
            root.loadSettings();
            root.requestUpdate();
        }
    }

    function loadSettings() {
        if (!root.pluginService)
            return;

        var binary = root.pluginService.loadPluginData(root.pluginId, "bicBinary", "bic");
        root.bicBinary = binary === null || binary === undefined || String(binary) === ""
                ? "bic" : String(binary);

        var directory = root.pluginService.loadPluginData(root.pluginId, "outDir", "");
        root.outDir = directory === null || directory === undefined ? "" : String(directory);

        var custom = root.pluginService.loadPluginData(root.pluginId, "lastCustomTarget", "1 MB");
        root.lastCustomTarget = custom === null || custom === undefined || String(custom) === ""
                ? "1 MB" : String(custom);

        var selectedPolicy = root.pluginService.loadPluginData(root.pluginId, "policy", "auto");
        selectedPolicy = String(selectedPolicy);
        root.policy = selectedPolicy === "document" || selectedPolicy === "photo" ? selectedPolicy : "auto";

        root.allowLowerQuality = root.pluginService.loadPluginData(root.pluginId, "allowLowerQuality", false) === true;
    }

    function loadHome() {
        Proc.runCommand("bicShrink.home", ["printenv", "HOME"], function (stdout, exitCode) {
            root.homeDir = exitCode === 0 ? String(stdout === null || stdout === undefined ? "" : stdout).trim() : "";
            root.homeLoaded = true;
            root.itemsChanged();
            root.requestUpdate();
        }, 0, 5000);
    }

    function requestUpdate() {
        if (root.pluginService && typeof root.pluginService.requestLauncherUpdate === "function")
            root.pluginService.requestLauncherUpdate(root.pluginId);
    }

    function makeItem(name, icon, comment, action) {
        return {
            name: name,
            icon: icon,
            comment: comment,
            action: action,
            categories: ["Built-in Compress"]
        };
    }

    function displayName(path) {
        var text = String(path === null || path === undefined ? "" : path);
        var slash = text.lastIndexOf("/");
        return slash < 0 ? text : text.slice(slash + 1);
    }

    function parentDirectory(path) {
        var text = String(path === null || path === undefined ? "" : path);
        var slash = text.lastIndexOf("/");
        if (slash < 0)
            return ".";
        if (slash === 0)
            return "/";
        return text.slice(0, slash);
    }

    function queryNeedsHome(query) {
        var text = String(query === null || query === undefined ? "" : query).trim();
        text = text.replace(/^!?shrink\s+/i, "").trim();
        if (text === "")
            return false;
        var space = text.search(/\s/);
        var first = space < 0 ? text : text.slice(0, space);
        var rest = space < 0 ? "" : text.slice(space + 1).trim();
        var path = Parser.parseTargetToken(first) !== null ? rest : text;
        return path.charAt(0) === "~";
    }

    function getItems(query) {
        if (!root.homeLoaded)
            return [makeItem("Reading home directory…", "material:hourglass_empty", "Waiting for HOME before expanding ~ paths.", "hint:")];

        var text = String(query === null || query === undefined ? "" : query);
        if (root.homeDir === "" && queryNeedsHome(text)) {
            return [makeItem("Home directory unavailable", "material:error", "HOME is not set. Use an absolute path.", "error:Cannot expand ~ because HOME is not set. Use an absolute path.")];
        }

        var items = [];

        var pendingItem = root.pendingWarningItem();

        // DMS closes the launcher after executeItem, so the post-probe warning
        // is delivered as a dedicated query the user reopens explicitly.
        if (text.toLowerCase() === "continue") {
            if (pendingItem)
                items.push(pendingItem);
            else
                items.push(makeItem("Nothing to continue", "material:info", "Run a compression first.", "hint:"));
            return items;
        }

        var result = Parser.parseQuery(text, root.homeDir, root.lastCustomTarget);

        if (result.kind === "hint") {
            items.push(makeItem("Built-in Compress", "material:compress", result.message, "hint:"));
        } else if (result.kind === "error") {
            items.push(makeItem("Built-in Compress", "material:error", result.message, "error:" + result.message));
        } else if (result.kind === "direct") {
            // DMS scores plugin results against the query text, so keep the
            // typed target token in the item name or the launcher filters it out.
            items.push(makeItem("Compress " + text, "material:compress", result.path, result.action));
        } else if (result.kind === "presets") {
            for (var i = 0; i < result.items.length; i++) {
                items.push(makeItem(result.items[i].label, "material:compress", result.path, result.items[i].action));
            }
        }

        if (pendingItem && (result.kind === "hint" || root.pendingWarningMatches(result.path)))
            items.unshift(pendingItem);

        if (root.lastResult && root.lastResult.output)
            items.push(makeItem("Open folder", "material:folder_open", root.lastResult.output, "folder:" + root.lastResult.output));

        return items;
    }

    function pendingWarningItem() {
        var p = root.pendingWarningValue();
        if (!p || !p.paths || p.paths.length === 0)
            return null;
        var firstPath = p.paths[0];
        var warnings = p.warnings || [];
        var parts = [];
        for (var i = 0; i < warnings.length; i++)
            parts.push(Parser.warningText(warnings[i]));
        parts.push("Choose Continue to compress anyway.");
        var comment = parts.join(" ");
        return makeItem("Continue with warnings", "material:warning", comment, Parser.makeAction("continue", p.targetBytes, firstPath));
    }

    function pendingWarningMatches(path) {
        var p = root.pendingWarningValue();
        return p && p.paths && p.paths.indexOf(path) !== -1;
    }

    function executeItem(item) {
        if (!item || item.action === null || item.action === undefined)
            return;

        var action = String(item.action);
        var separator = action.indexOf(":");
        var prefix = separator < 0 ? action : action.slice(0, separator);

        if (prefix === "folder") {
            var output = separator < 0 ? "" : action.slice(separator + 1);
            if (output !== "")
                Quickshell.execDetached(["xdg-open", parentDirectory(output)]);
            return;
        }

        if (prefix === "error") {
            ToastService.showInfo(item.name || "Built-in Compress", separator < 0 ? "Unknown error." : action.slice(separator + 1));
            return;
        }

        if (prefix === "hint") {
            ToastService.showInfo(item.name || "Built-in Compress", item.comment || "");
            return;
        }

        if (prefix !== "shrink" && prefix !== "continue") {
            console.warn("bicShrink: unknown action", action);
            return;
        }

        var parsed = Parser.parseAction(action);
        if (!parsed) {
            ToastService.showError("Built-in Compress", "Malformed launcher action.");
            return;
        }

        if (prefix === "continue") {
            root.takeConfirmedWarnings(parsed.path);
            var confirmed = root.engine.confirm();
            if (!confirmed) {
                ToastService.showInfo("Busy", "A compression is already running.");
            }
            return;
        }

        root.confirmedWarnings = [];
        // Do not clear another surface's pending confirmation here: engine.start()
        // rejects while a confirmation is outstanding, and clearing it would
        // silently discard the user's pending decision.
        var started = root.engine.start([parsed.path], parsed.targetBytes);
        if (started) {
            ToastService.showInfo("Compressing", displayName(parsed.path));
        } else {
            ToastService.showInfo("Busy", "A compression is already running or awaiting confirmation.");
        }
    }

    function takeConfirmedWarnings(path) {
        var p = root.pendingWarningValue();
        if (p && p.paths && p.paths.indexOf(path) !== -1)
            root.confirmedWarnings = (p.warnings || []).slice();
        else
            root.confirmedWarnings = [];
    }

    function unconfirmedWarnings(warnings) {
        var remaining = [];
        for (var i = 0; i < warnings.length; i++) {
            if (root.confirmedWarnings.indexOf(warnings[i]) === -1)
                remaining.push(warnings[i]);
        }
        return remaining;
    }

    function warningSummary(warnings) {
        var parts = [];
        for (var i = 0; i < warnings.length; i++)
            parts.push(Parser.warningText(warnings[i]));
        return parts.join(" ");
    }
}
