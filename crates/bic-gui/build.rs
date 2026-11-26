use std::path::PathBuf;
use std::process::Command;

fn main() {
    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new()
            .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer),
    )
    .unwrap();

    embed_windows_icon();
    embed_windows_identity();
}

/// Embed the shell icon resource into the executable on Windows targets only.
fn embed_windows_icon() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let windres = find_windres();
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is not set"));
    let object = out_dir.join("shell.o");
    let rc = PathBuf::from("../../integrations/windows/shell.rc");
    let ico = PathBuf::from("../../integrations/windows/assets/bic.ico");

    let status = Command::new(&windres)
        .arg("-i")
        .arg(&rc)
        .arg("-o")
        .arg(&object)
        .arg("-O")
        .arg("coff")
        .arg("-F")
        .arg("pe-x86-64")
        .status()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", windres.display()));
    assert!(
        status.success(),
        "{} failed with status {status}",
        windres.display()
    );

    println!("cargo:rustc-link-arg={}", object.display());
    println!("cargo:rerun-if-changed={}", rc.display());
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-env-changed=BIC_WINDRES");
}

/// Embed the Win32 side-by-side package identity as resource 1 / type 24
/// (RT_MANIFEST), side-by-side with M3a's untouched icon resource 101.
/// `BIC_APP_MANIFEST` selects an alternate stamped manifest for local builds.
fn embed_windows_identity() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let windows_dir = PathBuf::from("../../integrations/windows");
    let default_rc = windows_dir.join("identity.rc");
    let default_manifest = windows_dir.join("app.manifest");
    let override_manifest = std::env::var_os("BIC_APP_MANIFEST").map(PathBuf::from);
    let manifest = override_manifest
        .clone()
        .unwrap_or_else(|| default_manifest.clone());
    if !manifest.is_file() {
        panic!(
            "identity manifest not found: {} (set BIC_APP_MANIFEST to an existing file)",
            manifest.display()
        );
    }
    validate_identity_manifest(&manifest);

    let windres = find_windres();
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is not set"));
    let object = out_dir.join("identity.o");

    // The committed identity.rc contains the literal `1 24 "app.manifest"`.
    // For an override, generate the same resource directive in OUT_DIR and
    // resolve the file name from that manifest's directory instead.
    let (rc, work_dir) = match &override_manifest {
        Some(path) => {
            let absolute = path
                .canonicalize()
                .unwrap_or_else(|e| panic!("cannot resolve {}: {e}", path.display()));
            let file_name = absolute
                .file_name()
                .expect("identity manifest is a file")
                .to_string_lossy()
                .into_owned();
            let generated_rc = out_dir.join("identity_override.rc");
            std::fs::write(&generated_rc, format!("1 24 \"{file_name}\"\n"))
                .unwrap_or_else(|e| panic!("cannot write {}: {e}", generated_rc.display()));
            let parent = absolute
                .parent()
                .expect("identity manifest has a parent directory")
                .to_path_buf();
            (generated_rc, parent)
        }
        None => (default_rc.clone(), windows_dir),
    };

    let status = Command::new(&windres)
        .arg("-i")
        .arg(&rc)
        .arg("-o")
        .arg(&object)
        .arg("-O")
        .arg("coff")
        .arg("-F")
        .arg("pe-x86-64")
        .current_dir(&work_dir)
        .status()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", windres.display()));
    assert!(
        status.success(),
        "{} failed with status {status}",
        windres.display()
    );

    println!("cargo:rustc-link-arg={}", object.display());
    println!("cargo:rerun-if-changed={}", default_rc.display());
    println!("cargo:rerun-if-changed={}", default_manifest.display());
    if let Some(path) = &override_manifest {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-env-changed=BIC_APP_MANIFEST");
}

/// `BIC_APP_MANIFEST` must be a Win32 side-by-side `<assembly><msix>` resource,
/// not the `<Package>` Appx manifest stamped by `stamp-manifest`. Embedding the
/// latter would leave the GUI without package identity (0x80073D54) or produce
/// an unloadable resource. The release gate generates a valid override with
/// `cargo xtask stamp-msix-identity`; this guard fails the build early on a
/// wrong-type override instead of silently shipping a broken exe.
fn validate_identity_manifest(manifest: &PathBuf) {
    let text = std::fs::read_to_string(manifest)
        .unwrap_or_else(|e| panic!("cannot read identity manifest {}: {e}", manifest.display()));
    if !text.contains("<assembly") || !text.contains("<msix") {
        panic!(
            "identity manifest {} is not a Win32 side-by-side <assembly><msix> manifest; \
             use `cargo xtask stamp-msix-identity` to generate the GUI identity resource \
             (the <Package> AppxManifest.xml from `stamp-manifest` is for MakeAppx, not for embedding)",
            manifest.display()
        );
    }
}

/// Locate windres in the documented search order, reporting every attempt on failure.
fn find_windres() -> PathBuf {
    let mut attempted: Vec<String> = Vec::new();

    for var in ["BIC_WINDRES", "WINDRES"] {
        match std::env::var_os(var) {
            Some(value) => {
                let candidate = PathBuf::from(&value);
                attempted.push(format!("{var}={}", candidate.display()));
                if candidate.is_file() {
                    return candidate;
                }
            }
            None => attempted.push(format!("{var} (not set)")),
        }
    }

    match std::env::var_os("PATH") {
        Some(path) => {
            for dir in std::env::split_paths(&path) {
                for name in ["windres.exe", "windres"] {
                    let candidate = dir.join(name);
                    attempted.push(candidate.display().to_string());
                    if candidate.is_file() {
                        return candidate;
                    }
                }
            }
        }
        None => attempted.push("PATH (not set)".to_owned()),
    }

    for candidate in [
        r"C:\msys64\mingw64\bin\windres.exe",
        r"C:\msys64\usr\bin\windres.exe",
        r"C:\MinGW\bin\windres.exe",
        r"C:\Program Files\Git\mingw64\bin\windres.exe",
        r"C:\Program Files (x86)\Git\mingw64\bin\windres.exe",
        r"C:\Strawberry\c\bin\windres.exe",
    ] {
        let candidate = PathBuf::from(candidate);
        attempted.push(candidate.display().to_string());
        if candidate.is_file() {
            return candidate;
        }
    }

    panic!(
        "windres.exe not found; attempted in order:\n  {}",
        attempted.join("\n  ")
    );
}
