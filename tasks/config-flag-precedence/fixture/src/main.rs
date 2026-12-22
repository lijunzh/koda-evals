use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
usage: ferrypost [--backend NAME] [--endpoint URL] [--folder PATH] [--retries N] FILE...
       ferrypost --show";

fn settings_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("FERRYPOST_SETTINGS") {
        return Some(path.into());
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/ferrypost/settings"))
}

/// The settings file's text; a file that isn't there counts as empty.
fn saved_text() -> std::io::Result<String> {
    let Some(path) = settings_path() else {
        return Ok(String::new());
    };
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let saved = match saved_text() {
        Ok(text) => text,
        Err(e) => {
            eprintln!("ferrypost: can't read the settings file: {e}");
            return ExitCode::FAILURE;
        }
    };
    let run = match ferrypost::resolve(&saved, &args) {
        Ok(run) => run,
        Err(e) => {
            eprintln!("ferrypost: {e}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    if run.show {
        print!("{run}");
        return ExitCode::SUCCESS;
    }
    if run.files.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    }
    for file in &run.files {
        println!("PUT {} -> {}", file, run.target(file));
    }
    ExitCode::SUCCESS
}
