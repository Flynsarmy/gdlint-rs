//! Miscellaneous linter checks, ported from gdtoolkit's `misc_checks.py`.

use crate::ast::Tree;
use crate::config::Config;
use crate::if_return_checks::{no_elif_return_check, no_else_return_check};
use crate::problem::Problem;

pub fn lint(parse_tree: &Tree, config: &Config) -> Vec<Problem> {
    let mut problems = Vec::new();
    if !config.is_disabled("no-elif-return") {
        problems.extend(no_elif_return_check(parse_tree));
    }
    if !config.is_disabled("no-else-return") {
        problems.extend(no_else_return_check(parse_tree));
    }
    problems
}
