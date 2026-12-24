//! Compiles the Blueprint files under `ui/` to `GtkBuilder` XML with blueprint-compiler, then bundles that XML into the
//! one `GResource` the binary holds (ADR 0031). Neither tool is needed at run time.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("ui");
    let mut blueprints: Vec<PathBuf> = std::fs::read_dir("ui")
        .unwrap_or_else(|e| fail(&format!("ui/: {e}")))
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "blp"))
        .collect();
    blueprints.sort();
    for blueprint in &blueprints {
        println!("cargo::rerun-if-changed={}", blueprint.display());
    }
    println!("cargo::rerun-if-changed=ui/resources.gresource.xml");
    let status = Command::new("blueprint-compiler")
        .arg("batch-compile")
        .arg(&out)
        .arg("ui")
        .args(&blueprints)
        .status()
        .unwrap_or_else(|e| {
            fail(&format!(
                "blueprint-compiler: {e} (install blueprint-compiler)"
            ))
        });
    if !status.success() {
        fail("blueprint-compiler failed on the files under ui/");
    }
    glib_build_tools::compile_resources(
        &[out.as_path(), Path::new("ui")],
        "ui/resources.gresource.xml",
        "resources.gresource",
    );
}

fn fail(message: &str) -> ! {
    println!("cargo::error={message}");
    std::process::exit(1)
}
