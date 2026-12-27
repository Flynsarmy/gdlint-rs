//! `no-elif-return` and `no-else-return` checks, ported from gdtoolkit's
//! `if_return_checks.py`.

use crate::ast::{Node, Tree};
use crate::problem::Problem;

pub fn no_elif_return_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for if_stmt in find_if_stmts(parse_tree) {
        problems.extend(check_elif_problems(if_stmt));
    }
    problems
}

pub fn no_else_return_check(parse_tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    let trees_with_if_stmts = find_trees_with_if_stmts(parse_tree);
    for tree in trees_with_if_stmts {
        let var_names = find_var_names(tree);
        for if_stmt in find_if_stmts_among_children(tree) {
            problems.extend(check_else_problems(if_stmt, &var_names));
        }
    }
    problems
}

fn find_if_stmts(parse_tree: &Tree) -> Vec<&Tree> {
    parse_tree.find_pred(is_if_stmt)
}

fn check_elif_problems(if_stmt: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    let elif_branches = find_elif_branches_to_remove(if_stmt);
    for elif_branch in elif_branches {
        problems.push(Problem::new(
            "no-elif-return",
            "Unnecessary \"elif\" after \"return\"",
            elif_branch.line,
            elif_branch.column,
        ));
    }
    problems
}

fn find_elif_branches_to_remove(if_stmt: &Tree) -> Vec<&Tree> {
    let non_else_branches = get_non_else_branches(if_stmt);
    let elif_branches = get_elif_branches(if_stmt);
    let mut elif_branches_to_remove = Vec::new();
    for (i, non_else_branch) in non_else_branches.iter().enumerate() {
        if i + 1 >= non_else_branches.len() {
            break;
        }
        if !check_if_it_always_returns(non_else_branch) {
            break;
        }
        if let Some(elif_branch) = elif_branches.get(i) {
            elif_branches_to_remove.push(*elif_branch);
        }
    }
    elif_branches_to_remove
}

fn find_trees_with_if_stmts(parse_tree: &Tree) -> Vec<&Tree> {
    parse_tree.find_pred(has_if_stmt)
}

fn find_var_names(tree: &Tree) -> Vec<String> {
    let func_var_stmts = find_func_var_stmts_among_children(tree);
    func_var_stmts
        .into_iter()
        .filter_map(find_var_name)
        .collect()
}

fn check_else_problems(if_stmt: &Tree, parent_var_names: &[String]) -> Vec<Problem> {
    let else_branch = match find_else_branch_that_might_be_removed(if_stmt) {
        Some(branch) => branch,
        None => return Vec::new(),
    };
    let else_var_names = find_var_names(else_branch);
    if else_var_names
        .iter()
        .any(|name| parent_var_names.contains(name))
    {
        return Vec::new();
    }
    vec![Problem::new(
        "no-else-return",
        "Unnecessary \"else\" after \"return\"",
        else_branch.line,
        else_branch.column,
    )]
}

fn find_else_branch_that_might_be_removed(if_stmt: &Tree) -> Option<&Tree> {
    if !has_else_branch(if_stmt) {
        return None;
    }
    let non_else_branches = get_non_else_branches(if_stmt);
    if !non_else_branches
        .iter()
        .all(|branch| check_if_it_always_returns(branch))
    {
        return None;
    }
    get_else_branch(if_stmt)
}

fn check_if_it_always_returns(tree: &Tree) -> bool {
    if has_return_stmt(tree) {
        return true;
    }
    if has_if_stmt_that_always_returns(tree) {
        return true;
    }
    if has_match_stmt_that_always_returns(tree) {
        return true;
    }
    false
}

fn check_if_if_stmt_always_returns(if_stmt: &Tree) -> bool {
    if !has_else_branch(if_stmt) {
        return false;
    }
    let if_stmt_branches = get_if_stmt_branches(if_stmt);
    if_stmt_branches
        .iter()
        .all(|branch| check_if_it_always_returns(branch))
}

fn check_if_match_stmt_always_returns(match_stmt: &Tree) -> bool {
    if !has_wildcard_pattern_branch(match_stmt) {
        return false;
    }
    let match_stmt_branches = get_match_stmt_branches(match_stmt);
    match_stmt_branches
        .iter()
        .all(|branch| check_if_it_always_returns(branch))
}

fn has_return_stmt(tree: &Tree) -> bool {
    !find_return_stmts_among_children(tree).is_empty()
}

fn has_if_stmt(tree: &Tree) -> bool {
    !find_if_stmts_among_children(tree).is_empty()
}

fn has_if_stmt_that_always_returns(tree: &Tree) -> bool {
    let if_stmts = find_if_stmts_among_children(tree);
    if_stmts
        .iter()
        .any(|if_stmt| check_if_if_stmt_always_returns(if_stmt))
}

fn has_else_branch(if_stmt: &Tree) -> bool {
    let if_stmt_branches = get_if_stmt_branches(if_stmt);
    if_stmt_branches.iter().any(|branch| is_else_branch(branch))
}

fn has_match_stmt_that_always_returns(tree: &Tree) -> bool {
    let match_stmts = find_match_stmts_among_children(tree);
    match_stmts
        .iter()
        .any(|match_stmt| check_if_match_stmt_always_returns(match_stmt))
}

fn has_wildcard_pattern_branch(match_stmt: &Tree) -> bool {
    let match_stmt_branches = get_match_stmt_branches(match_stmt);
    match_stmt_branches
        .iter()
        .any(|branch| is_wildcard_pattern_branch(branch))
}

fn find_var_name(func_var_stmt: &Tree) -> Option<String> {
    // Python: func_var_stmt.children[0].children[0].value
    func_var_stmt
        .children
        .first()
        .and_then(Node::tree_ref)
        .and_then(|t| t.children.first())
        .and_then(|n| n.token_ref())
        .map(|t| t.value.clone())
}

fn find_func_var_stmts_among_children(tree: &Tree) -> Vec<&Tree> {
    find_stmts_among_children(tree, "func_var_stmt")
}

fn find_if_stmts_among_children(tree: &Tree) -> Vec<&Tree> {
    find_stmts_among_children(tree, "if_stmt")
}

fn find_match_stmts_among_children(tree: &Tree) -> Vec<&Tree> {
    find_stmts_among_children(tree, "match_stmt")
}

fn find_return_stmts_among_children(tree: &Tree) -> Vec<&Tree> {
    find_stmts_among_children(tree, "return_stmt")
}

fn find_stmts_among_children<'a>(tree: &'a Tree, suffix: &str) -> Vec<&'a Tree> {
    let mut stmts = Vec::new();
    for child in &tree.children {
        if let Some(child_tree) = child.tree_ref() {
            if child_tree.rule.ends_with(suffix) {
                stmts.push(child_tree);
            }
        }
    }
    stmts
}

fn is_if_stmt(tree: &Tree) -> bool {
    tree.rule == "if_stmt"
}

fn is_elif_branch(if_stmt_branch: &Tree) -> bool {
    if_stmt_branch.rule == "elif_branch"
}

fn is_else_branch(if_stmt_branch: &Tree) -> bool {
    if_stmt_branch.rule == "else_branch"
}

fn is_wildcard_pattern_branch(match_stmt_branch: &Tree) -> bool {
    // Python: pattern = match_stmt_branch.children[0].children[0]
    let pattern = match_stmt_branch
        .children
        .first()
        .and_then(Node::tree_ref)
        .and_then(|t| t.children.first());
    match pattern.and_then(Node::tree_ref) {
        Some(pattern) => pattern.rule == "wildcard_pattern",
        None => false,
    }
}

fn get_if_stmt_branches(if_stmt: &Tree) -> Vec<&Tree> {
    if_stmt.children.iter().filter_map(Node::tree_ref).collect()
}

fn get_match_stmt_branches(match_stmt: &Tree) -> Vec<&Tree> {
    match_stmt
        .children
        .iter()
        .skip(1)
        .filter_map(Node::tree_ref)
        .collect()
}

fn get_elif_branches(if_stmt: &Tree) -> Vec<&Tree> {
    let if_stmt_branches = get_if_stmt_branches(if_stmt);
    if_stmt_branches
        .into_iter()
        .filter(|branch| is_elif_branch(branch))
        .collect()
}

fn get_else_branch(if_stmt: &Tree) -> Option<&Tree> {
    let if_stmt_branches = get_if_stmt_branches(if_stmt);
    if_stmt_branches
        .into_iter()
        .find(|branch| is_else_branch(branch))
}

fn get_non_else_branches(if_stmt: &Tree) -> Vec<&Tree> {
    let if_stmt_branches = get_if_stmt_branches(if_stmt);
    if_stmt_branches
        .into_iter()
        .filter(|branch| !is_else_branch(branch))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Node;

    fn stmt(rule: &str, line: usize) -> Node {
        Node::tree(Tree::with_pos(rule, vec![], line, 1, line, 1))
    }

    #[test]
    fn reports_else_after_return() {
        let if_branch = Tree::with_pos("if_branch", vec![stmt("return_stmt", 2)], 2, 1, 3, 1);
        let else_branch = Tree::with_pos("else_branch", vec![stmt("return_stmt", 4)], 4, 1, 5, 1);
        let if_stmt = Tree::with_pos(
            "if_stmt",
            vec![Node::tree(if_branch), Node::tree(else_branch)],
            2,
            1,
            5,
            1,
        );
        let root = Tree::new("file", vec![Node::tree(if_stmt)]);
        assert!(no_elif_return_check(&root).is_empty());
        let problems = no_else_return_check(&root);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].name, "no-else-return");
        assert_eq!(problems[0].line, 4);
    }
}
