//! Basic linter checks, ported from gdtoolkit's `linter/basic_checks.py`.

use std::collections::{HashMap, HashSet};

use crate::ast::{find_name_token_among_children, Node, Tree};
use crate::config::Config;
use crate::problem::Problem;

pub fn lint(parse_tree: &Tree, config: &Config) -> Vec<Problem> {
    let mut problems = Vec::new();
    if !config.is_disabled("unnecessary-pass") {
        problems.extend(unnecessary_pass_check(parse_tree));
    }
    if !config.is_disabled("expression-not-assigned") {
        problems.extend(expression_not_assigned_check(parse_tree));
    }
    if !config.is_disabled("duplicated-load") {
        problems.extend(duplicated_load_check(parse_tree));
    }
    if !config.is_disabled("unused-argument") {
        problems.extend(unused_argument_check(parse_tree));
    }
    if !config.is_disabled("comparison-with-itself") {
        problems.extend(comparison_with_itself_check(parse_tree));
    }
    problems
}

fn find_stmts_among_children<'a>(tree: &'a Tree, suffix: &str) -> Vec<&'a Tree> {
    tree.children
        .iter()
        .filter_map(Node::tree_ref)
        .filter(|child| child.rule.ends_with(suffix))
        .collect()
}

fn unnecessary_pass_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for node in parse_tree.iter_subtrees() {
        let pass_stmts = find_stmts_among_children(node, "pass_stmt");
        let all_stmts = find_stmts_among_children(node, "_stmt");
        if pass_stmts.len() < all_stmts.len() {
            for pass_stmt in pass_stmts {
                problems.push(Problem::new(
                    "unnecessary-pass",
                    "\"pass\" statement not necessary",
                    pass_stmt.line,
                    pass_stmt.column,
                ));
            }
        }
    }
    problems
}

fn remove_outer_parentheses<'a>(node: &'a Node) -> &'a Node {
    if let Some(tree) = node.tree_ref() {
        if tree.rule == "par_expr" {
            if let Some(child) = tree.children.first() {
                return remove_outer_parentheses(child);
            }
        }
    }
    node
}

fn expression_not_assigned_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for expr_stmt in parse_tree.find_data("expr_stmt") {
        let Some(expr) = expr_stmt.children.first() else {
            continue;
        };
        let Some(actual_expression) = expr
            .tree_ref()
            .and_then(|expr_tree| expr_tree.children.first())
        else {
            continue;
        };
        let actual_expression = remove_outer_parentheses(actual_expression);
        let allowed = actual_expression
            .tree_ref()
            .map(|tree| {
                matches!(
                    tree.rule.as_str(),
                    "assnmnt_expr"
                        | "await_expr"
                        | "standalone_call"
                        | "getattr_call"
                        | "string"
                        | "lambda"
                )
            })
            .unwrap_or(false);
        if !allowed {
            problems.push(Problem::new(
                "expression-not-assigned",
                "expression is not asigned, and hence it can be removed",
                actual_expression.line(),
                actual_expression.column(),
            ));
        }
    }
    problems
}

fn duplicated_load_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut loaded_strings: HashSet<String> = HashSet::new();
    let mut calls = parse_tree.find_data("standalone_call");
    calls.sort_by_key(|rule| rule.line);
    for call in calls {
        let Some(name_token) = call.children.first().and_then(Node::token_ref) else {
            continue;
        };
        let callee_name = name_token.value.as_str();
        if callee_name != "load" && callee_name != "preload" {
            continue;
        }
        if call.children.len() <= 1 {
            continue;
        }
        let Some(string_rule) = call.children[1].tree_ref() else {
            continue;
        };
        if string_rule.rule != "string" {
            continue;
        }
        let Some(string_token) = string_rule.children.first().and_then(Node::token_ref) else {
            continue;
        };
        let loaded_string = string_token.value.clone();
        if loaded_strings.contains(&loaded_string) {
            problems.push(Problem::new(
                "duplicated-load",
                format!("duplicated loading of {}", loaded_string),
                string_rule.line,
                string_rule.column,
            ));
        } else {
            loaded_strings.insert(loaded_string);
        }
    }
    problems
}

struct ArgumentDefinition<'t> {
    name: String,
    count: usize,
    token: &'t crate::ast::Token,
}

fn unused_argument_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for func_def in parse_tree.find_data("func_def") {
        let Some(func_header) = func_def.children.first().and_then(Node::tree_ref) else {
            continue;
        };
        let func_args = func_header
            .children
            .get(1)
            .and_then(Node::tree_ref)
            .filter(|tree| tree.rule == "func_args");
        let Some(func_args) = func_args else {
            continue;
        };

        let mut argument_definitions: Vec<ArgumentDefinition> = Vec::new();
        for func_arg in func_args
            .children
            .iter()
            .filter_map(Node::tree_ref)
            .filter(|child| child.rule != "trailing_comma")
        {
            let name_tree = if func_arg.rule == "func_arg_variadic" {
                func_arg
                    .children
                    .first()
                    .and_then(Node::tree_ref)
                    .unwrap_or(func_arg)
            } else {
                func_arg
            };
            let Some(arg_name_token) = find_name_token_among_children(name_tree) else {
                continue;
            };
            let arg_name = arg_name_token.value.clone();
            if let Some(existing) = argument_definitions
                .iter_mut()
                .find(|definition| definition.name == arg_name)
            {
                existing.count += 1;
                existing.token = arg_name_token;
            } else {
                argument_definitions.push(ArgumentDefinition {
                    name: arg_name,
                    count: 1,
                    token: arg_name_token,
                });
            }
        }

        let mut name_occurrences: HashMap<&str, usize> = HashMap::new();
        for xnode in func_def.iter_subtrees() {
            for node in &xnode.children {
                if let Node::Token(token) = node {
                    if token.kind == "NAME" {
                        *name_occurrences.entry(token.value.as_str()).or_insert(0) += 1;
                    }
                }
            }
        }

        for argument in argument_definitions {
            let occurrences = name_occurrences
                .get(argument.name.as_str())
                .copied()
                .unwrap_or(0);
            if argument.count == occurrences && !argument.name.starts_with('_') {
                problems.push(Problem::new(
                    "unused-argument",
                    format!("unused function argument '{}'", argument.name),
                    argument.token.line,
                    argument.token.column,
                ));
            }
        }
    }
    problems
}

fn nodes_equal(left: &Node, right: &Node) -> bool {
    match (left, right) {
        (Node::Tree(left), Node::Tree(right)) => {
            left.rule == right.rule
                && left.children.len() == right.children.len()
                && left
                    .children
                    .iter()
                    .zip(right.children.iter())
                    .all(|(left_child, right_child)| nodes_equal(left_child, right_child))
        }
        (Node::Token(left), Node::Token(right)) => {
            left.kind == right.kind && left.value == right.value
        }
        _ => false,
    }
}

fn comparison_with_itself_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for comparison in parse_tree.find_data("comparison") {
        if comparison.children.len() == 3
            && nodes_equal(&comparison.children[0], &comparison.children[2])
        {
            problems.push(Problem::new(
                "comparison-with-itself",
                "Redundant comparison",
                comparison.line,
                comparison.column,
            ));
        }
    }
    problems
}
