mod platform;

use std::process::ExitCode;

use quick_ui_renderer::run_native;

fn run() -> Result<(), String> {
    let root = platform::project_root()?;
    let main_ui = root.join("ui/screens/main.qui");
    let program = quick_ui_compiler::compile_file_with_version(
        &main_ui,
        &platform::app_version(&root)?,
    )
    .map_err(|diagnostics| {
        let mut message = format!("{}: declaration errors:", main_ui.display());
        for diagnostic in diagnostics {
            message.push_str(&format!("\n  {diagnostic}"));
        }
        message
    })?;
    let options = platform::native_options(&root)?;
    run_native(program, options)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
