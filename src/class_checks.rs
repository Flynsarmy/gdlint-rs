//! Class-level linter checks, ported from gdtoolkit's `linter/class_checks.py`.

use crate::ast::{find_name_token_among_children, Node, Tree};
use crate::config::Config;
use crate::problem::Problem;
use crate::semantic::{is_function_public, AbstractSyntaxTree, Annotation, Class, Statement};

pub fn lint(parse_tree: &Tree, config: &Config) -> Vec<Problem> {
    let ast = AbstractSyntaxTree::new(parse_tree);
    let mut problems = Vec::new();
    if !config.is_disabled("class-definitions-order") {
        problems.extend(class_definitions_order_check(
            &config.class_definitions_order,
            &ast,
        ));
    }
    problems
}

fn class_definitions_order_check(order: &[String], ast: &AbstractSyntaxTree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for a_class in &ast.all_classes {
        problems.extend(class_definitions_order_check_for_class(a_class, order));
    }
    problems
}

fn class_definitions_order_check_for_class(a_class: &Class, order: &[String]) -> Vec<Problem> {
    let mut problems = Vec::new();
    if order.is_empty() {
        return problems;
    }
    let mut current_section = order[0].clone();
    for statement in &a_class.statements {
        if is_statement_irrelevant(statement) {
            continue;
        }
        let statement_section = map_statement_to_section(statement);
        let current_section_rank = order.iter().position(|section| section == &current_section);
        let section_rank = order
            .iter()
            .position(|section| section == &statement_section);
        match (current_section_rank, section_rank) {
            (Some(current_section_rank), Some(section_rank)) => {
                if section_rank >= current_section_rank {
                    current_section = statement_section;
                } else {
                    let class_name = a_class.name.clone().unwrap_or_else(|| "None".to_string());
                    problems.push(Problem::new(
                        "class-definitions-order",
                        format!("Definition out of order in {}", class_name),
                        statement.lark_node.line,
                        statement.lark_node.column,
                    ));
                }
            }
            _ => {
                problems.push(Problem::new(
                    "class-definitions-order",
                    format!(
                        "Definition order not specified for '{}' or '{}', please fix/re-generate your gdlintrc file",
                        current_section, statement_section
                    ),
                    statement.lark_node.line,
                    statement.lark_node.column,
                ));
            }
        }
    }
    problems
}

fn is_statement_irrelevant(statement: &Statement) -> bool {
    if statement.kind == "pass_stmt" {
        return true;
    }
    if statement.kind == "annotation" {
        return Annotation::new(statement.lark_node).name != "tool";
    }
    if statement.kind == "class_def" {
        return true;
    }
    false
}

fn map_statement_to_section(statement: &Statement) -> String {
    match statement.kind {
        "class_var_stmt" => {
            if statement
                .annotations
                .iter()
                .any(|annotation| annotation.name.starts_with("export"))
            {
                return "exports".to_string();
            }
            if statement
                .annotations
                .iter()
                .any(|annotation| annotation.name == "onready")
            {
                return format!(
                    "onready{}vars",
                    class_var_stmt_visibility(statement.lark_node)
                );
            }
            format!("{}vars", class_var_stmt_visibility(statement.lark_node))
        }
        "signal_stmt" => "signals".to_string(),
        "extends_stmt" => "extends".to_string(),
        "classname_extends_stmt" => "extends".to_string(),
        "enum_stmt" => "enums".to_string(),
        "classname_stmt" => "classnames".to_string(),
        "const_stmt" => "consts".to_string(),
        "annotation" if Annotation::new(statement.lark_node).name == "tool" => "tools".to_string(),
        "func_def" => "others".to_string(),
        "static_func_def" => "others".to_string(),
        "abstract_func_def" => "others".to_string(),
        "docstr_stmt" => "docstrings".to_string(),
        "static_class_var_stmt" => "staticvars".to_string(),
        other => other.to_string(),
    }
}

fn class_var_stmt_visibility(class_var_stmt: &Tree) -> &'static str {
    let some_var_stmt = class_var_stmt.children.first().and_then(Node::tree_ref);
    let name = some_var_stmt
        .and_then(find_name_token_among_children)
        .map(|token| token.value.as_str())
        .unwrap_or("");
    if is_function_public(name) {
        "pub"
    } else {
        "prv"
    }
}
