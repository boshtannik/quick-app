use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const UI_ROOT: &str = "ui";
const MAIN_UI_FILE: &str = "ui/screens/main.qui";
const LIBRARY_FILE: &str = "framework/quick_ui.slint";
const GENERATED_SLINT_FILE: &str = "quick_ui_generated.slint";
const GENERATED_MODEL_FILE: &str = "quick_ui_model.rs";

fn print_rerun_directives(path: &Path) {
    if path.is_dir() {
        let Ok(entries) = fs::read_dir(path) else { return };
        for entry in entries.flatten() {
            print_rerun_directives(&entry.path());
        }
    } else {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    print_rerun_directives(&manifest_dir.join(UI_ROOT));

    let app_version = env::var("CARGO_PKG_VERSION")?;
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    let program = quick_ui_compiler::compile_file_with_version(
        manifest_dir.join(MAIN_UI_FILE),
        &app_version,
    )
    .map_err(|errors| {
        let mut message = String::from("Quick UI declaration errors:\n");
        for error in errors {
            message.push_str(&format!("  {error}\n"));
        }
        message
    })?;

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let generated_slint = out_dir.join(GENERATED_SLINT_FILE);
    fs::write(&generated_slint, quick_ui_compiler::generate_slint(&program))?;
    let generated_model = out_dir.join(GENERATED_MODEL_FILE);
    fs::write(&generated_model, quick_ui_compiler::generate_rust_model(&program))?;

    let config = slint_build::CompilerConfiguration::new()
        .with_edition((1, 20))
        .with_library_paths(HashMap::from([(
            "quick-ui".to_string(),
            manifest_dir.join(LIBRARY_FILE),
        )]));
    slint_build::compile_with_config(generated_slint, config)?;
    Ok(())
}
