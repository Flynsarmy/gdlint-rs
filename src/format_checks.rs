use crate::config::Config;
use crate::problem::Problem;

/// Split text into lines following Python's `str.splitlines()` rules:
/// splits on CR, LF, CRLF, VT, FF, FS, GS, RS, NEL, LS and PS, does not yield
/// an extra empty line after a trailing line break, and yields `[""]` for a
/// string consisting solely of a single line break.
pub(crate) fn splitlines(text: &str) -> Vec<&str> {
    fn is_line_break(c: char) -> bool {
        matches!(
            c,
            '\n' | '\r'
                | '\u{000b}'
                | '\u{000c}'
                | '\u{001c}'
                | '\u{001d}'
                | '\u{001e}'
                | '\u{0085}'
                | '\u{2028}'
                | '\u{2029}'
        )
    }

    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if is_line_break(c) {
            lines.push(&text[start..index]);
            if c == '\r' {
                if let Some(&(_, '\n')) = chars.peek() {
                    chars.next();
                    start = index + 2;
                } else {
                    start = index + 1;
                }
            } else {
                start = index + c.len_utf8();
            }
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn has_mixed_tabs_and_spaces(line: &str) -> bool {
    let leading_tabs = line.chars().take_while(|&c| c == '\t').count();
    if leading_tabs > 0 {
        return line[leading_tabs..].starts_with(' ');
    }
    let leading_spaces = line.chars().take_while(|&c| c == ' ').count();
    if leading_spaces > 0 {
        return line[leading_spaces..].starts_with('\t');
    }
    false
}

pub fn lint(gdscript_code: &str, config: &Config) -> Vec<Problem> {
    let lines = splitlines(gdscript_code);
    let mut problems = Vec::new();

    if !config.is_disabled("max-line-length") {
        let threshold = config.max_line_length;
        let tab_characters = config.tab_characters;
        for (line_number, line) in lines.iter().enumerate() {
            let length: usize = line
                .chars()
                .map(|c| if c == '\t' { tab_characters } else { 1 })
                .sum();
            if length > threshold {
                problems.push(Problem::new(
                    "max-line-length",
                    format!("Max allowed line length ({}) exceeded", threshold),
                    line_number + 1,
                    0,
                ));
            }
        }
    }

    if !config.is_disabled("max-file-lines") {
        let threshold = config.max_file_lines;
        if lines.len() > threshold {
            problems.push(Problem::new(
                "max-file-lines",
                format!("Max allowed file lines num ({}) exceeded", threshold),
                lines.len(),
                0,
            ));
        }
    }

    if !config.is_disabled("trailing-whitespace") {
        for (line_number, line) in lines.iter().enumerate() {
            if line.chars().last().map_or(false, |c| c.is_whitespace()) {
                problems.push(Problem::new(
                    "trailing-whitespace",
                    "Trailing whitespace(s)",
                    line_number + 1,
                    0,
                ));
            }
        }
    }

    if !config.is_disabled("mixed-tabs-and-spaces") {
        for (line_number, line) in lines.iter().enumerate() {
            if has_mixed_tabs_and_spaces(line) {
                problems.push(Problem::new(
                    "mixed-tabs-and-spaces",
                    "Mixed tabs and spaces",
                    line_number + 1,
                    0,
                ));
            }
        }
    }

    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python_basics() {
        assert_eq!(splitlines(""), Vec::<&str>::new());
        assert_eq!(splitlines("\n"), vec![""]);
        assert_eq!(splitlines("a\n"), vec!["a"]);
        assert_eq!(splitlines("a\n\n"), vec!["a", ""]);
        assert_eq!(splitlines("a\r\nb\rc"), vec!["a", "b", "c"]);
        assert_eq!(splitlines("a\r"), vec!["a"]);
        assert_eq!(splitlines("a\r\n"), vec!["a"]);
        assert_eq!(splitlines("a\r\r\nb"), vec!["a", "", "b"]);
        assert_eq!(splitlines("\n\n\n"), vec!["", "", ""]);
        assert_eq!(
            splitlines("\u{000b}\u{000c}\u{001c}\u{001d}\u{001e}\u{0085}\u{2028}\u{2029}"),
            vec!["", "", "", "", "", "", "", ""]
        );
        assert_eq!(splitlines("a\u{0085}b"), vec!["a", "b"]);
    }

    #[test]
    fn max_line_length_counts_chars_and_tabs() {
        let mut config = Config::default();
        config.max_line_length = 4;
        let problems = lint("abcd\nabcde\n\tx\n", &config);
        let names: Vec<_> = problems.iter().map(|p| (p.name.as_str(), p.line)).collect();
        assert_eq!(names, vec![("max-line-length", 2)]);
    }

    #[test]
    fn detects_trailing_ws_and_mixed_indent() {
        let problems = lint("func foo():\n    pass \n", &Config::default());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].name, "trailing-whitespace");
        assert_eq!(problems[0].line, 2);

        let problems = lint(
            "class X:\n    func foo():\n    \tpass\n",
            &Config::default(),
        );
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].name, "mixed-tabs-and-spaces");
        assert_eq!(problems[0].line, 3);
    }

    #[test]
    fn ordering_and_disable_filtering() {
        let mut config = Config::default();
        config.max_line_length = 2;
        config.max_file_lines = 1;
        let code = "aaaa \n\t b \n";
        let problems = lint(code, &config);
        let names: Vec<_> = problems.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "max-line-length",
                "max-line-length",
                "max-file-lines",
                "trailing-whitespace",
                "trailing-whitespace",
                "mixed-tabs-and-spaces"
            ]
        );
        config.disable.push("max-line-length".to_string());
        let problems = lint(code, &config);
        assert!(problems.iter().all(|p| p.name != "max-line-length"));
    }

    #[test]
    fn max_file_lines_reports_total_lines() {
        let code = vec!["pass"; 1001].join("\n");
        let problems = lint(&code, &Config::default());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].name, "max-file-lines");
        assert_eq!(problems[0].line, 1001);
    }
}
