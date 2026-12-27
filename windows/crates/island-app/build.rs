//! Gives the executable its icon and version information, using the Windows SDK resource
//! compiler. No crate needed. Without the SDK the build still works, only without them.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/dynamic-island.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(compiler) = resource_compiler() else {
        println!("cargo:warning=rc.exe introuvable : exécutable sans icône ni version");
        return;
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icon = manifest.join("assets/dynamic-island.ico");
    let number = |name: &str| env::var(name).expect("version");
    let version = number("CARGO_PKG_VERSION");
    let parts = format!(
        "{},{},{},0",
        number("CARGO_PKG_VERSION_MAJOR"),
        number("CARGO_PKG_VERSION_MINOR"),
        number("CARGO_PKG_VERSION_PATCH")
    );
    let script = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {parts}
PRODUCTVERSION {parts}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040c04b0"
    BEGIN
      VALUE "CompanyName", "Zenox-PR"
      VALUE "FileDescription", "Dynamic Island"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "dynamic-island"
      VALUE "LegalCopyright", "Copyright 2026 Zenox-PR. PolyForm Noncommercial 1.0.0"
      VALUE "OriginalFilename", "dynamic-island.exe"
      VALUE "ProductName", "Dynamic Island"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x040c, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "\\\\"),
    );
    let source = out.join("app.rc");
    let compiled = out.join("app.res");
    fs::write(&source, script).expect("resource script");
    let status = Command::new(compiler)
        .arg("/nologo")
        .arg("/fo")
        .arg(&compiled)
        .arg(&source)
        .status()
        .expect("rc.exe");
    assert!(status.success(), "rc.exe a échoué");
    println!("cargo:rustc-link-arg-bins={}", compiled.display());
}

/// The newest x64 `rc.exe` of the installed Windows SDKs.
fn resource_compiler() -> Option<PathBuf> {
    let root = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join(r"Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = fs::read_dir(root)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path().join(r"x64\rc.exe")))
        .filter(|path| path.is_file())
        .collect();
    found.sort();
    found.pop()
}
