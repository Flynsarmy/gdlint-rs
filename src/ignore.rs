use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;

use crate::format_checks::splitlines;

fn ignore_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"#\s*gdlint\s*:\s*ignore\s*=\s*([^,]+(,[^,]+)*)").expect("valid regex")
    })
}

fn disable_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"#\s*gdlint\s*:\s*disable\s*=\s*([^,]+(,[^,]+)*)").expect("valid regex")
    })
}

fn enable_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"#\s*gdlint\s*:\s*enable\s*=\s*([^,]+(,[^,]+)*)").expect("valid regex")
    })
}

fn parse_problem_names(captures: &regex::Captures<'_>) -> Vec<String> {
    match captures.get(1) {
        Some(matched) => matched
            .as_str()
            .split(',')
            .map(|problem| problem.trim().to_string())
            .collect(),
        None => Vec::new(),
    }
}

fn fetch_ignored_problems_per_lines(gdscript_code: &str) -> HashMap<usize, HashSet<String>> {
    let mut lines_to_ignored_problems: HashMap<usize, HashSet<String>> = HashMap::new();
    for (line_index, line) in splitlines(gdscript_code).iter().enumerate() {
        let line_no = line_index + 1;
        if let Some(captures) = ignore_regex().captures(line) {
            let entry = lines_to_ignored_problems.entry(line_no).or_default();
            for problem in parse_problem_names(&captures) {
                entry.insert(problem);
            }
        }
    }
    lines_to_ignored_problems
}

struct Range {
    begin: usize,
    end: usize,
}

fn fetch_problem_inactivity_ranges(gdscript_code: &str) -> HashMap<String, Vec<Range>> {
    let lines = splitlines(gdscript_code);
    let last_line_no = lines.len();

    let mut problem_inactivity_ranges: HashMap<String, Vec<Range>> = HashMap::new();

    for (line_index, line) in lines.iter().enumerate() {
        let line_no = line_index + 1;
        if let Some(captures) = disable_regex().captures(line) {
            let disable_from_next_line = !line.trim().starts_with('#');
            for problem in parse_problem_names(&captures) {
                problem_inactivity_ranges
                    .entry(problem)
                    .or_default()
                    .push(Range {
                        begin: line_no + usize::from(disable_from_next_line),
                        end: last_line_no,
                    });
            }
        }
    }

    for (line_index, line) in lines.iter().enumerate() {
        let line_no = line_index + 1;
        if let Some(captures) = enable_regex().captures(line) {
            for problem in parse_problem_names(&captures) {
                if let Some(ranges) = problem_inactivity_ranges.get_mut(&problem) {
                    for range in ranges.iter_mut() {
                        range.end = range.end.min(line_no);
                    }
                }
            }
        }
    }

    problem_inactivity_ranges
}

/// Port of gdtoolkit's `_fetch_problem_inactivity_lines`: maps each problem
/// name to the set of 1-based line numbers on which it is suppressed.
pub fn fetch_problem_inactivity_lines(gdscript_code: &str) -> HashMap<String, HashSet<usize>> {
    let mut problem_inactivity_lines: HashMap<String, HashSet<usize>> = HashMap::new();
    let lines_to_ignored_problems = fetch_ignored_problems_per_lines(gdscript_code);
    for (line, problems) in lines_to_ignored_problems {
        for problem in problems {
            let entry = problem_inactivity_lines.entry(problem).or_default();
            entry.insert(line);
            entry.insert(line + 1);
        }
    }

    let problem_inactivity_ranges = fetch_problem_inactivity_ranges(gdscript_code);
    for (problem, ranges) in problem_inactivity_ranges {
        let entry = problem_inactivity_lines.entry(problem).or_default();
        for range in ranges {
            if range.begin <= range.end {
                for line in range.begin..=range.end {
                    entry.insert(line);
                }
            }
        }
    }

    problem_inactivity_lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_marks_this_and_next_line() {
        let code = "\n# gdlint: ignore = function-name, function-argument-name\nfunc SomeName(someArg):\n    pass\n";
        let map = fetch_problem_inactivity_lines(code);
        let lines = map.get("function-name").unwrap();
        assert!(lines.contains(&2));
        assert!(lines.contains(&3));
        assert!(!lines.contains(&4));
        let lines = map.get("function-argument-name").unwrap();
        assert!(lines.contains(&2));
        assert!(lines.contains(&3));
    }

    #[test]
    fn disable_and_enable_ranges() {
        let code = "\n# gdlint: disable=function-name\nfunc some_Button_pressed():\n    pass\n# gdlint: enable=function-name\nfunc some_Button_pressed():\n    pass\n";
        let map = fetch_problem_inactivity_lines(code);
        let lines = map.get("function-name").unwrap();
        // Leading empty line means disable comment is line 2, enable is line 5.
        assert!(lines.contains(&2));
        assert!(lines.contains(&3));
        assert!(lines.contains(&4));
        assert!(lines.contains(&5));
        assert!(!lines.contains(&6));
    }

    #[test]
    fn disable_on_code_line_starts_next_line() {
        let code = "pass # gdlint: disable=unused-argument\nfunc f(a):\n    pass\n# gdlint: enable=unused-argument\n";
        let map = fetch_problem_inactivity_lines(code);
        let lines = map.get("unused-argument").unwrap();
        assert!(!lines.contains(&1));
        assert!(lines.contains(&2));
        assert!(lines.contains(&3));
        assert!(lines.contains(&4));
    }

    #[test]
    fn multiple_problems_in_one_directive() {
        let code = "# gdlint:disable = max-public-methods,no-else-return\n";
        let map = fetch_problem_inactivity_lines(code);
        assert!(map.get("max-public-methods").unwrap().contains(&1));
        assert!(map.get("no-else-return").unwrap().contains(&1));
    }
}
