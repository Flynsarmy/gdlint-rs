use crate::config::Config;
use crate::problem::Problem;
use crate::{
    basic_checks, class_checks, design_checks, format_checks, ignore, misc_checks, name_checks,
    parser,
};

pub fn lint_code(code: &str, config: &Config) -> Result<Vec<Problem>, String> {
    let parse_tree = parser::parse(code).map_err(|err| err.to_string())?;
    let mut problems = Vec::new();
    problems.extend(design_checks::lint(&parse_tree, config));
    problems.extend(format_checks::lint(code, config));
    problems.extend(name_checks::lint(&parse_tree, config));
    problems.extend(class_checks::lint(&parse_tree, config));
    problems.extend(basic_checks::lint(&parse_tree, config));
    problems.extend(misc_checks::lint(&parse_tree, config));

    let inactive = ignore::fetch_problem_inactivity_lines(code);
    problems.retain(|problem| {
        inactive
            .get(&problem.name)
            .map(|lines| !lines.contains(&problem.line))
            .unwrap_or(true)
    });
    Ok(problems)
}
