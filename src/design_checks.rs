//! Design linter checks, ported from gdtoolkit's `linter/design_checks.py`.

use crate::ast::Tree;
use crate::config::Config;
use crate::problem::Problem;
use crate::semantic::{is_function_public, AbstractSyntaxTree};

pub fn lint(parse_tree: &Tree, config: &Config) -> Vec<Problem> {
    let ast = AbstractSyntaxTree::new(parse_tree);
    let mut problems = Vec::new();
    if !config.is_disabled("max-public-methods") {
        problems.extend(max_public_methods_check(config.max_public_methods, &ast));
    }
    if !config.is_disabled("max-returns") {
        problems.extend(max_returns_check(config.max_returns, &ast));
    }
    if !config.is_disabled("function-arguments-number") {
        problems.extend(function_args_num_check(
            config.function_arguments_number,
            &ast,
        ));
    }
    problems
}

fn function_args_num_check(threshold: usize, ast: &AbstractSyntaxTree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for function in &ast.all_functions {
        if function.parameters.len() > threshold {
            problems.push(Problem::new(
                "function-arguments-number",
                format!(
                    "Function \"{}\" has more than {} arguments",
                    function.name, threshold
                ),
                function.lark_node.line,
                function.lark_node.column,
            ));
        }
    }
    problems
}

fn max_public_methods_check(threshold: usize, ast: &AbstractSyntaxTree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for a_class in &ast.all_classes {
        let mut public_functions = 0;
        for function in &a_class.functions {
            if is_function_public(&function.name) {
                public_functions += 1;
            }
        }
        if public_functions > threshold {
            let class_name = match &a_class.name {
                Some(name) => format!("Class {}", name),
                None => "Global scope class".to_string(),
            };
            problems.push(Problem::new(
                "max-public-methods",
                format!(
                    "\"{}\" has more than {} public methods (functions)",
                    class_name, threshold
                ),
                a_class.lark_node.line,
                a_class.lark_node.column,
            ));
        }
    }
    problems
}

fn max_returns_check(threshold: usize, ast: &AbstractSyntaxTree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for function in &ast.all_functions {
        let mut returns = Vec::new();
        for statement in &function.all_statements {
            if statement.kind == "return_stmt" {
                returns.push(statement);
            }
        }
        if returns.len() > threshold {
            let last_return = returns[returns.len() - 1];
            problems.push(Problem::new(
                "max-returns",
                format!(
                    "Function \"{}\" has more than {} return statements",
                    function.name, threshold
                ),
                last_return.lark_node.line,
                last_return.lark_node.column,
            ));
        }
    }
    problems
}
