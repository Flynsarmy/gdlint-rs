//! Name convention checks, ported from gdtoolkit's `name_checks.py`.

use std::collections::HashMap;

use regex::Regex;

use crate::ast::{find_name_token_among_children, Node, Token, Tree};
use crate::config::Config;
use crate::problem::Problem;

pub fn lint(parse_tree: &Tree, config: &Config) -> Vec<Problem> {
    let rule_name_tokens = gather_rule_name_tokens(
        parse_tree,
        &[
            "class_def",
            "func_def",
            "classname_stmt",
            "signal_stmt",
            "enum_named",
            "enum_element",
            "for_stmt",
            "for_stmt_typed",
            "func_arg_regular",
            "func_arg_inf",
            "func_arg_typed",
        ],
        |_| true,
    );

    let func_var_not_load = gather_rule_name_tokens(parse_tree, &["func_var_stmt"], |x| {
        !has_load_or_preload_call_expr(x)
    });
    let func_var_preload =
        gather_rule_name_tokens(parse_tree, &["func_var_stmt"], has_preload_call_expr);
    let const_not_load = gather_rule_name_tokens(parse_tree, &["const_stmt"], |x| {
        !has_load_or_preload_call_expr(x)
    });
    let const_load =
        gather_rule_name_tokens(parse_tree, &["const_stmt"], has_load_or_preload_call_expr);
    let class_var_not_load = gather_rule_name_tokens(parse_tree, &["class_var_stmt"], |x| {
        !has_load_or_preload_call_expr(x)
    });
    let class_var_load = gather_rule_name_tokens(
        parse_tree,
        &["class_var_stmt"],
        has_load_or_preload_call_expr,
    );

    let mut problems = Vec::new();

    let checks: Vec<(&str, Vec<&Token>, &str, &str)> = vec![
        (
            "function-name",
            get_tokens(&rule_name_tokens, "func_def"),
            "function-name",
            "Function name \"{}\" is not valid",
        ),
        (
            "sub-class-name",
            get_tokens(&rule_name_tokens, "class_def"),
            "sub-class-name",
            "Class name \"{}\" is not valid",
        ),
        (
            "class-name",
            get_tokens(&rule_name_tokens, "classname_stmt"),
            "class-name",
            "Class name \"{}\" is not valid",
        ),
        (
            "signal-name",
            get_tokens(&rule_name_tokens, "signal_stmt"),
            "signal-name",
            "Signal name \"{}\" is not valid",
        ),
        (
            "enum-name",
            get_tokens(&rule_name_tokens, "enum_named"),
            "enum-name",
            "Enum name \"{}\" is not valid",
        ),
        (
            "enum-element-name",
            get_tokens(&rule_name_tokens, "enum_element"),
            "enum-element-name",
            "Enum element name \"{}\" is not valid",
        ),
        (
            "loop-variable-name",
            [
                get_tokens(&rule_name_tokens, "for_stmt"),
                get_tokens(&rule_name_tokens, "for_stmt_typed"),
            ]
            .concat(),
            "loop-variable-name",
            "Loop variable name \"{}\" is not valid",
        ),
        (
            "function-argument-name",
            [
                get_tokens(&rule_name_tokens, "func_arg_regular"),
                get_tokens(&rule_name_tokens, "func_arg_inf"),
                get_tokens(&rule_name_tokens, "func_arg_typed"),
            ]
            .concat(),
            "function-argument-name",
            "Function argument name \"{}\" is not valid",
        ),
        (
            "function-variable-name",
            get_tokens(&func_var_not_load, "func_var_stmt"),
            "function-variable-name",
            "Function-scope variable name \"{}\" is not valid",
        ),
        (
            "function-preload-variable-name",
            get_tokens(&func_var_preload, "func_var_stmt"),
            "function-preload-variable-name",
            "Function-scope preload variable name \"{}\" is not valid",
        ),
        (
            "constant-name",
            get_tokens(&const_not_load, "const_stmt"),
            "constant-name",
            "Constant name \"{}\" is not valid",
        ),
        (
            "load-constant-name",
            get_tokens(&const_load, "const_stmt"),
            "load-constant-name",
            "Constant (load/preload) name \"{}\" is not valid",
        ),
        (
            "class-variable-name",
            get_tokens(&class_var_not_load, "class_var_stmt"),
            "class-variable-name",
            "Class-scope variable name \"{}\" is not valid",
        ),
        (
            "class-load-variable-name",
            get_tokens(&class_var_load, "class_var_stmt"),
            "class-load-variable-name",
            "Class-scope load/preload variable name \"{}\" is not valid",
        ),
    ];

    for (rule, tokens, problem_name, template) in checks {
        if config.is_disabled(rule) {
            continue;
        }
        let regex_pattern = match rule {
            "function-name" => &config.function_name,
            "sub-class-name" => &config.sub_class_name,
            "class-name" => &config.class_name,
            "signal-name" => &config.signal_name,
            "enum-name" => &config.enum_name,
            "enum-element-name" => &config.enum_element_name,
            "loop-variable-name" => &config.loop_variable_name,
            "function-argument-name" => &config.function_argument_name,
            "function-variable-name" => &config.function_variable_name,
            "function-preload-variable-name" => &config.function_preload_variable_name,
            "constant-name" => &config.constant_name,
            "load-constant-name" => &config.load_constant_name,
            "class-variable-name" => &config.class_variable_name,
            "class-load-variable-name" => &config.class_load_variable_name,
            _ => unreachable!(),
        };
        problems.extend(generic_name_check(
            regex_pattern,
            &tokens,
            problem_name,
            template,
        ));
    }

    problems
}

fn get_tokens<'a>(map: &HashMap<String, Vec<&'a Token>>, rule: &str) -> Vec<&'a Token> {
    map.get(rule).cloned().unwrap_or_default()
}

fn generic_name_check(
    name_regex: &str,
    name_tokens: &[&Token],
    problem_name: &str,
    description_template: &str,
) -> Vec<Problem> {
    // Python's `re.fullmatch` anchors at both ends without alternation escapes
    // leaking; use non-capturing group with \A and \z.
    let regex = Regex::new(&format!(r"\A(?:{})\z", name_regex)).unwrap();
    let mut problems = Vec::new();
    for name_token in name_tokens {
        let name = &name_token.value;
        if !regex.is_match(name) {
            problems.push(Problem::new(
                problem_name,
                description_template.replace("{}", name),
                name_token.line,
                name_token.column,
            ));
        }
    }
    problems
}

fn gather_rule_name_tokens<'a, P>(
    parse_tree: &'a Tree,
    rules: &[&str],
    predicate: P,
) -> HashMap<String, Vec<&'a Token>>
where
    P: Fn(&Tree) -> bool,
{
    let mut name_tokens_per_rule: HashMap<String, Vec<&Token>> = rules
        .iter()
        .map(|rule| ((*rule).to_string(), Vec::new()))
        .collect();

    for node in parse_tree.iter_subtrees() {
        if rules.contains(&node.rule.as_str()) {
            let rule_name = node.rule.clone();
            let (name_token, predicate_outcome) =
                if let Some(token) = find_name_token_among_children(node) {
                    (Some(token), predicate(node))
                } else if let Some(first) = node.children.first().and_then(Node::tree_ref) {
                    (find_name_token_among_children(first), predicate(first))
                } else {
                    (None, false)
                };
            if let Some(token) = name_token {
                if predicate_outcome {
                    name_tokens_per_rule
                        .entry(rule_name)
                        .or_default()
                        .push(token);
                }
            }
        }
    }
    name_tokens_per_rule
}

fn has_load_or_preload_call_expr(tree: &Tree) -> bool {
    has_call_expr_name_in(tree, &["load", "preload"])
}

fn has_preload_call_expr(tree: &Tree) -> bool {
    has_call_expr_name_in(tree, &["preload"])
}

fn has_call_expr_name_in(tree: &Tree, legal_names: &[&str]) -> bool {
    for child in &tree.children {
        if let Some(child_tree) = child.tree_ref() {
            if child_tree.rule == "expr" {
                if child_tree.children.len() == 1 {
                    if let Some(standalone_call) = child_tree.children[0]
                        .tree_ref()
                        .filter(|t| t.rule == "standalone_call")
                    {
                        if let Some(name_token) = find_name_token_among_children(standalone_call) {
                            return legal_names.contains(&name_token.value.as_str());
                        }
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Node, Token};

    fn name_token(value: &str) -> Node {
        Node::token(Token::new("NAME", value, 1, 1))
    }

    fn standalone_call(name: &str) -> Tree {
        Tree::new("standalone_call", vec![name_token(name)])
    }

    fn call_expr(name: &str) -> Tree {
        Tree::new("expr", vec![Node::tree(standalone_call(name))])
    }

    #[test]
    fn flags_invalid_function_name() {
        let func = Tree::new(
            "func_def",
            vec![
                Node::token(Token::new("NAME", "BadName", 3, 5)),
                Node::tree(Tree::new("func_body", vec![])),
            ],
        );
        let root = Tree::new("file", vec![Node::tree(func)]);
        let problems = lint(&root, &Config::default());
        assert!(problems
            .iter()
            .any(|p| p.name == "function-name" && p.line == 3 && p.column == 5));
    }

    #[test]
    fn distinguishes_load_constant() {
        let good = Tree::new(
            "const_stmt",
            vec![name_token("GoodConst"), Node::tree(call_expr("load"))],
        );
        let bad_load = Tree::new(
            "const_stmt",
            vec![name_token("bad_const"), Node::tree(call_expr("load"))],
        );
        let bad_const = Tree::new("const_stmt", vec![name_token("bad_const")]);
        let root = Tree::new(
            "file",
            vec![
                Node::tree(good),
                Node::tree(bad_load),
                Node::tree(bad_const),
            ],
        );
        let problems = lint(&root, &Config::default());
        let load_problems: Vec<_> = problems
            .iter()
            .filter(|p| p.name == "load-constant-name")
            .collect();
        assert_eq!(load_problems.len(), 1);
        assert_eq!(
            load_problems[0].description,
            "Constant (load/preload) name \"bad_const\" is not valid"
        );
        let constant_problems: Vec<_> = problems
            .iter()
            .filter(|p| p.name == "constant-name")
            .collect();
        assert_eq!(constant_problems.len(), 1);
    }
}
