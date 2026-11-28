// Pure query/report helpers for the Dux Shell launcher plugin.
// No processes, no I/O: everything here is a function of its arguments.

var HINT_MESSAGE = "Use !shrink <path> or !shrink <target> <path>; paths must be absolute or start with ~.";
var MIN_TARGET_BYTES = 10000;

function decimalValue(number, multiplier) {
    var decimal = number.replace(/,/g, ".");
    var parts = decimal.split(".");
    if (parts.length > 2) {
        return null;
    }

    var whole = parts[0];
    var frac = parts.length === 2 ? parts[1] : null;
    if (whole === "" && frac === null) {
        return null;
    }
    if (whole !== "" && !/^\d+$/.test(whole)) {
        return null;
    }
    if (frac !== null && (frac === "" || !/^\d+$/.test(frac))) {
        return null;
    }

    var base = whole === "" ? 0 : Number(whole);
    if (!isFinite(base) || base > Number.MAX_SAFE_INTEGER) {
        return null;
    }
    var value = base * multiplier;
    if (!isFinite(value)) {
        return null;
    }
    if (frac !== null) {
        // Keep the first nine fractional digits: any remainder contributes well
        // under one byte even with the largest multiplier, and nine digits stay
        // exactly representable when multiplied by 1048576.
        var keep = Math.min(frac.length, 9);
        var digits = Number(frac.slice(0, keep));
        var scale = Math.pow(10, keep);
        value += Math.floor((digits * multiplier + scale / 2) / scale);
    }
    return value;
}

function parseTargetToken(token) {
    if (token === null || token === undefined) {
        return null;
    }
    var compact = String(token).replace(/\s/g, "");
    var lower = compact.toLowerCase();
    var number = compact;
    var multiplier = 1;

    if (lower.slice(-2) === "kb") {
        number = compact.slice(0, -2);
        multiplier = 1024;
    } else if (lower.slice(-2) === "mb") {
        number = compact.slice(0, -2);
        multiplier = 1048576;
    } else if (lower.slice(-1) === "k") {
        number = compact.slice(0, -1);
        multiplier = 1024;
    } else if (lower.slice(-1) === "m") {
        number = compact.slice(0, -1);
        multiplier = 1048576;
    }

    var value = decimalValue(number, multiplier);
    return value !== null && value >= MIN_TARGET_BYTES ? value : null;
}

function expandTilde(path, home) {
    var text = String(path === null || path === undefined ? "" : path);
    var base = String(home === null || home === undefined ? "" : home).replace(/\/+$/, "");
    if (text === "~") {
        return base === "" ? "/" : base;
    }
    if (text.slice(0, 2) === "~/") {
        return (base === "" ? "" : base) + text.slice(1);
    }
    return text;
}

function makeAction(prefix, targetBytes, path) {
    return String(prefix) + ":" + String(targetBytes) + ":" + String(path);
}

function parseAction(action) {
    if (action === null || action === undefined) {
        return null;
    }
    var text = String(action);
    var first = text.indexOf(":");
    var second = first < 0 ? -1 : text.indexOf(":", first + 1);
    if (first < 1 || second <= first + 1 || second === text.length - 1) {
        return null;
    }
    var targetBytes = Number(text.slice(first + 1, second));
    if (!isFinite(targetBytes)) {
        return null;
    }
    return {
        prefix: text.slice(0, first),
        targetBytes: targetBytes,
        path: text.slice(second + 1)
    };
}

function parseQuery(query, home, lastCustomTarget) {
    var text = String(query === null || query === undefined ? "" : query).trim();
    // Depending on the launcher path, the trigger word may still be present in
    // the query passed to getItems. Strip it so the grammar works for
    // "shrink <path>", "!shrink <path>", and plain "<path>" alike.
    text = text.replace(/^!?shrink\s+/i, "").trim();
    if (text === "") {
        return {kind: "hint", message: HINT_MESSAGE};
    }

    var space = text.search(/\s/);
    var token = space < 0 ? text : text.slice(0, space);
    var remainder = space < 0 ? "" : text.slice(space + 1).trim();
    var target = parseTargetToken(token);

    if (target !== null) {
        if (remainder === "") {
            return {kind: "error", message: "Missing path after the target."};
        }
        if (remainder.charAt(0) !== "/" && remainder.charAt(0) !== "~") {
            return {kind: "error", message: "Path must be absolute or start with ~."};
        }
        var directPath = expandTilde(remainder, home);
        return {
            kind: "direct",
            path: directPath,
            targetBytes: target,
            action: makeAction("shrink", target, directPath)
        };
    }

    if (text.charAt(0) !== "/" && text.charAt(0) !== "~") {
        return {kind: "error", message: "Path must be absolute or start with ~."};
    }
    var presetPath = expandTilde(text, home);
    var custom = parseTargetToken(lastCustomTarget);
    if (custom === null) {
        custom = 1048576;
    }
    var presets = [
        {label: "To 500 KB", targetBytes: 512000},
        {label: "To 1 MB", targetBytes: 1048576},
        {label: "To 2 MB", targetBytes: 2097152},
        {label: "Custom… (" + String(lastCustomTarget) + ")", targetBytes: custom}
    ];
    var items = [];
    for (var i = 0; i < presets.length; i++) {
        items.push({
            label: presets[i].label,
            action: makeAction("shrink", presets[i].targetBytes, presetPath),
            targetBytes: presets[i].targetBytes
        });
    }
    return {kind: "presets", path: presetPath, items: items};
}

function probeWarnings(probeObject) {
    var warnings = [];
    if (!probeObject) {
        return warnings;
    }
    if (probeObject.signed) {
        warnings.push("signature_invalidated");
    }
    if (probeObject.encrypted) {
        warnings.push("encrypted");
    }
    if (probeObject.animated) {
        warnings.push("animated_refused");
    }
    return warnings;
}

function reportWarnings(report) {
    if (!report || !report.files || report.files.length === 0) {
        return [];
    }
    var all = [];
    for (var i = 0; i < report.files.length; i++) {
        var warnings = report.files[i] ? report.files[i].warnings : null;
        if (warnings === null || warnings === undefined)
            continue;
        for (var w = 0; w < warnings.length; w++) {
            if (all.indexOf(warnings[w]) === -1)
                all.push(warnings[w]);
        }
    }
    return all;
}

function warningText(warning) {
    switch (String(warning === null || warning === undefined ? "" : warning)) {
    case "signature_invalidated":
        return "This PDF is digitally signed — the compressed copy will not be signed.";
    case "encrypted":
        return "This file is encrypted and cannot be compressed.";
    case "animated_refused":
        return "Animation frames will be dropped in the compressed copy.";
    case "unsupported_format":
        return "This file format is not supported for compression.";
    default:
        return "Unexpected warning: " + String(warning) + ".";
    }
}

function formatReport(report, exitCode) {
    var file = report && report.files && report.files.length > 0 ? report.files[0] : {};
    var outBytes = file.out_bytes === null || file.out_bytes === undefined ? 0 : file.out_bytes;
    var code = Number(exitCode);

    if (code === 0) {
        return {title: "Compressed", message: String(outBytes) + " bytes"};
    }
    if (code === 1) {
        return {
            title: "Over target",
            message: "Produced " + String(outBytes) + " bytes but did not reach the target."
        };
    }
    if (code === 2) {
        return {
            title: "Configuration error",
            message: "Check the bic binary path, settings, and target size (minimum 10000 bytes)."
        };
    }
    if (code === 3) {
        return {
            title: "Compression failed",
            message: "Cannot read, probe, or decode this file."
        };
    }
    if (code === 4) {
        var closest = file.min_achievable_bytes === null || file.min_achievable_bytes === undefined
                ? 0 : file.min_achievable_bytes;
        return {
            title: "Target unreachable",
            message: "Closest achievable: " + String(closest) + " bytes"
        };
    }
    if (code === 124) {
        return {title: "Compression interrupted", message: "Compression timed out after 120 seconds."};
    }
    return {
        title: "Compression interrupted",
        message: "The compression process did not finish (exit code " + String(exitCode) + ")."
    };
}
