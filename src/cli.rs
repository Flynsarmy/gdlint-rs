use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{self, Config};
use crate::linter::lint_code;
use crate::problem::Problem;

const VERSION: &str = "4.5.0";

const HELP: &str = "GDScript linter

A tool for diagnosing typical GDScript code problems.
On success and the exitcode is 0.
On failure, python exception or list of problems is shown and exitcode is non-zero.

Usage:
  gdlint <path>... [options]
  gdlint -d

Options:
  -d --dump-default-config   Dump default config to 'gdlintrc' file
  -v --verbose               Show extra prints
  -h --help                  Show this screen.
  --version                  Show version.
";

const USAGE: &str = "Usage:
  gdlint <path>... [options]
  gdlint -d";

/// Strip Rust's ` (os error N)` suffix so error strings match Python's
/// `OSError.strerror` (e.g. "No such file or directory").
fn strerror(error: &io::Error) -> String {
    let text = error.to_string();
    if text.ends_with(')') {
        if let Some(index) = text.rfind(" (os error ") {
            if text[index + " (os error ".len()..text.len() - 1]
                .chars()
                .all(|c| c.is_ascii_digit())
            {
                return text[..index].to_string();
            }
        }
    }
    text
}

fn print_usage_error() -> i32 {
    eprintln!("{}", USAGE);
    1
}

fn dump_default_config() -> i32 {
    let path = Path::new("gdlintrc");
    if path.exists() {
        eprintln!("Cannot dump default config: 'gdlintrc' already exists");
        return 1;
    }
    match fs::write(path, config::dump_default_yaml()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Cannot write 'gdlintrc': {}", strerror(&error));
            1
        }
    }
}

fn walk_directory(
    directory: &Path,
    excluded_directories: &HashSet<String>,
    files: &mut Vec<PathBuf>,
) {
    let read_dir = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        entries.push(entry);
    }
    entries.sort_by_key(|entry| entry.file_name());

    let mut subdirectories = Vec::new();
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !excluded_directories.contains(&name) {
                subdirectories.push(path);
            }
        } else {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".gd") {
                files.push(path);
            }
        }
    }
    for subdirectory in subdirectories {
        walk_directory(&subdirectory, excluded_directories, files);
    }
}

/// Port of gdtoolkit's `find_gd_files_from_paths`: directories are walked
/// recursively (pruning directories whose base name is excluded, like
/// `os.walk`), and non-directory arguments are returned as given.
fn find_gd_files_from_paths(
    paths: &[PathBuf],
    excluded_directories: &HashSet<String>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            walk_directory(path, excluded_directories, &mut files);
        } else {
            files.push(path.clone());
        }
    }
    files
}

fn json_escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len() + 2);
    output.push('"');
    for c in text.chars() {
        match c {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{0008}' => output.push_str("\\b"),
            '\u{000c}' => output.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                output.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => output.push(c),
        }
    }
    output.push('"');
    output
}

struct JsonProblem {
    file: String,
    problem: Problem,
}

struct JsonError {
    file: String,
    message: String,
}

fn emit_json(problems: &[JsonProblem], errors: &[JsonError]) -> i32 {
    let mut output = String::from("{\"problems\":[");
    for (index, item) in problems.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push_str(&format!(
            "{{\"file\":{},\"line\":{},\"column\":{},\"name\":{},\"description\":{}}}",
            json_escape(&item.file),
            item.problem.line,
            item.problem.column,
            json_escape(&item.problem.name),
            json_escape(&item.problem.description),
        ));
    }
    output.push_str("],\"errors\":[");
    for (index, item) in errors.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push_str(&format!(
            "{{\"file\":{},\"message\":{}}}",
            json_escape(&item.file),
            json_escape(&item.message),
        ));
    }
    output.push_str("]}");
    println!("{}", output);
    if !problems.is_empty() || !errors.is_empty() {
        1
    } else {
        0
    }
}

/// Entry point for the `gdlint` binary.
///
/// Standard mode matches gdtoolkit 4.5.0: problems are printed to stderr as
/// `{file}:{line}: Error: {description} ({name})`, parse/IO errors to stderr,
/// the summary is printed, and the exit code is 1 when any problem/error was
/// found (0 otherwise). `-d` writes the default config to `./gdlintrc` without
/// linting and exits 0 on success.
///
/// Hidden mode: `--json` suppresses normal output and prints a single JSON
/// object to stdout:
/// `{"problems":[{"file","line","column","name","description"}],
///   "errors":[{"file","message"}]}`
/// The exit code is 1 when either list is non-empty, 0 otherwise.
pub fn run() -> i32 {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();

    for arg in &args {
        if let Some(text) = arg.to_str() {
            if text == "-h" || text == "--help" {
                print!("{}", HELP);
                return 0;
            }
        }
    }
    for arg in &args {
        if arg == "--version" {
            println!("gdlint {}", VERSION);
            return 0;
        }
    }

    let mut dump = false;
    let mut verbose = false;
    let mut json = false;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut end_of_options = false;

    for arg in args {
        if !end_of_options {
            if let Some(text) = arg.to_str() {
                match text {
                    "--" => {
                        end_of_options = true;
                        continue;
                    }
                    "-d" | "--dump-default-config" => {
                        dump = true;
                        continue;
                    }
                    "-v" | "--verbose" => {
                        verbose = true;
                        continue;
                    }
                    "--json" => {
                        json = true;
                        continue;
                    }
                    other if other.starts_with('-') && other != "-" => {
                        return print_usage_error();
                    }
                    _ => {}
                }
            }
        }
        paths.push(PathBuf::from(arg));
    }

    if dump {
        return dump_default_config();
    }

    if paths.is_empty() {
        return print_usage_error();
    }

    let cwd = match std::env::current_dir() {
        Ok(directory) => directory,
        Err(error) => {
            eprintln!("Cannot determine current directory: {}", strerror(&error));
            return 1;
        }
    };
    let config_path = config::find_config_file(&cwd);
    let config: Config = match config::load_config(&cwd) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{}", error);
            return 1;
        }
    };

    if verbose {
        match &config_path {
            Some(path) => println!("INFO:root:Config file found: '{}'", path.display()),
            None => {
                println!("INFO:root:No 'gdlintrc' nor '.gdlintrc' found. Using default config...")
            }
        }
        println!("INFO:root:Loaded config:");
        for line in config.to_yaml_string().lines() {
            println!("INFO:root:{}", line);
        }
    }

    let files = find_gd_files_from_paths(&paths, &config.excluded_directories);

    let mut problems_total: usize = 0;
    let mut json_problems: Vec<JsonProblem> = Vec::new();
    let mut json_errors: Vec<JsonError> = Vec::new();

    for file_path in files {
        let display_path = file_path.display().to_string();
        let content = match fs::read_to_string(&file_path) {
            Ok(content) => content,
            Err(error) => {
                let message = format!("Cannot open file '{}': {}", display_path, strerror(&error));
                if json {
                    json_errors.push(JsonError {
                        file: display_path,
                        message,
                    });
                } else {
                    eprintln!("{}", message);
                }
                problems_total += 1;
                continue;
            }
        };

        match lint_code(&content, &config) {
            Ok(problems) => {
                if problems.is_empty() {
                    continue;
                }
                problems_total += problems.len();
                if json {
                    for problem in problems {
                        json_problems.push(JsonProblem {
                            file: display_path.clone(),
                            problem,
                        });
                    }
                } else {
                    for problem in problems {
                        eprintln!(
                            "{}:{}: Error: {} ({})",
                            display_path, problem.line, problem.description, problem.name
                        );
                    }
                }
            }
            Err(message) => {
                if json {
                    json_errors.push(JsonError {
                        file: display_path,
                        message,
                    });
                } else {
                    eprintln!("{}:\n{}", display_path, message);
                }
                problems_total += 1;
            }
        }
    }

    if json {
        return emit_json(&json_problems, &json_errors);
    }

    if problems_total > 0 {
        eprintln!(
            "Failure: {} problem{} found",
            problems_total,
            if problems_total == 1 { "" } else { "s" }
        );
        return 1;
    }

    println!("Success: no problems found");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escape_handles_special_chars() {
        assert_eq!(json_escape("a\"b\\c\n\t"), "\"a\\\"b\\\\c\\n\\t\"");
    }

    #[test]
    fn strerror_strips_os_error_suffix() {
        let error = io::Error::from_raw_os_error(2);
        assert_eq!(strerror(&error), "No such file or directory");
    }
}
