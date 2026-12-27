//! Rust equivalent of gdtoolkit's `common/ast.py`.
//!
//! Builds a semantic view of the parse tree (classes, statements, functions,
//! parameters and annotations). Statement trees share sub-statements through
//! `Rc` so flattening `all_sub_statements` mirrors Python's shared references
//! without duplicating the whole subtree.

use std::ops::Deref;
use std::rc::Rc;

use crate::ast::{find_name_token_among_children, find_tree_among_children, Node, Tree};

const STANDALONE_ANNOTATIONS: &[&str] = &[
    "abstract",
    "export_category",
    "export_group",
    "export_subgroup",
    "icon",
    "tool",
    "warning_ignore_start",
    "warning_ignore_restore",
];

const NON_STANDALONE_WARNING_IGNORES: &[&str] = &[
    // Variable used but never assigned.
    "unassigned_variable",
    // Variable never assigned but used in an assignment operation (+=, *=, etc).
    "unassigned_variable_op_assign",
    // Function parameter is never used.
    "unused_parameter",
    // A global class or function has the same name as variable.
    "shadowed_global_identifier",
    // Variable name matches existing name in enclosing scope.
    "shadowed_variable",
    // Variable name matches existing name in base class.
    "shadowed_variable_base_class",
    // Code after a return statement.
    "unreachable_code",
    // Pattern in a match statement after a catch all pattern (wildcard or bind).
    "unreachable_pattern",
    // Expression not assigned to a variable.
    "standalone_expression",
    // Return value of ternary expression is discarded.
    "standalone_ternary",
    // Possible values of a ternary if are not mutually compatible.
    "incompatible_ternary",
    // Variable/parameter/function has no static type, explicitly specified or implicitly inferred.
    "untyped_declaration",
    // Variable/constant/parameter has an implicitly inferred static type.
    "inferred_declaration",
    // Property not found in the detected type (but can be in subtypes).
    "unsafe_property_access",
    // Function not found in the detected type (but can be in subtypes).
    "unsafe_method_access",
    // Casting a `variant` value to non-`variant`.
    "unsafe_cast",
    // Function call argument is of a supertype of the required type.
    "unsafe_call_argument",
    // Function returns void but returned a call to a function that can't be type checked.
    "unsafe_void_return",
    // Function call returns something but the value isn't used.
    "return_value_discarded",
    // A static method was called on an instance of a class instead of on the class itself.
    "static_called_on_instance",
    // Await is used but expression is synchronous (not a signal nor a coroutine).
    "redundant_await",
    // Expression for assert argument is always true.
    "assert_always_true",
    // Expression for assert argument is always false.
    "assert_always_false",
    // Integer divide by integer, decimal part is discarded.
    "integer_division",
    // Float value into an integer slot, precision is lost.
    "narrowing_conversion",
    // An integer value was used as an enum value without casting.
    "int_as_enum_without_cast",
    // An integer value was used as an enum value without matching enum member.
    "int_as_enum_without_match",
    // A variable with an enum type does not have a default value. the default will be set to `0`
    // instead of the first enum value.
    "enum_variable_without_default",
    // The keyword is deprecated and should be replaced.
    "deprecated_keyword",
    // The identifier contains misleading characters that can be confused. e.g. "usеr"
    // (has cyrillic "е" instead of latin "e").
    "confusable_identifier",
    // The parent block declares an identifier with the same name below.
    "confusable_local_declaration",
    // The identifier will be shadowed below in the block.
    "confusable_local_usage",
    // Reassigning lambda capture does not modify the outer local variable.
    "confusable_capture_reassignment",
    // The declaration uses type inference but the value is typed as variant.
    "inference_on_variant",
    // The script method overrides a native one, this may not work as intended.
    "native_method_override",
];

/// Returns true when a function is public (does not start with an underscore).
pub fn is_function_public(function_name: &str) -> bool {
    !function_name.starts_with('_')
}

/// Port of `formatter/annotation.py::is_non_standalone_annotation`.
pub fn is_non_standalone_annotation(statement: &Tree) -> bool {
    if statement.rule != "annotation" {
        return false;
    }
    let Some(name) = statement
        .children
        .first()
        .and_then(Node::token_ref)
        .map(|token| token.value.as_str())
    else {
        return false;
    };
    if STANDALONE_ANNOTATIONS.contains(&name) {
        return false;
    }
    if name != "warning_ignore" {
        return true;
    }
    let Some(ignoree) = warning_ignore_first_arg(statement) else {
        return false;
    };
    let ignoree = ignoree.trim_matches('"');
    NON_STANDALONE_WARNING_IGNORES.contains(&ignoree)
}

fn warning_ignore_first_arg<'a>(annotation: &'a Tree) -> Option<&'a str> {
    let args = annotation.children.get(1)?.tree_ref()?;
    let first_arg = args.children.first()?;
    let string_tree = first_arg.tree_ref()?;
    let token = string_tree.children.first()?.token_ref()?;
    Some(token.value.as_str())
}

/// Abstract representation of an annotation.
#[derive(Clone, Debug)]
pub struct Annotation<'a> {
    pub lark_node: &'a Tree,
    pub name: String,
}

impl<'a> Annotation<'a> {
    pub fn new(node: &'a Tree) -> Self {
        let name = node
            .children
            .first()
            .and_then(Node::token_ref)
            .map(|token| token.value.clone())
            .unwrap_or_default();
        Self {
            lark_node: node,
            name,
        }
    }
}

/// Abstract representation of a statement.
#[derive(Debug)]
pub struct Statement<'a> {
    pub lark_node: &'a Tree,
    pub kind: &'a str,
    pub annotations: Vec<Annotation<'a>>,
    pub sub_statements: Vec<Rc<Statement<'a>>>,
    pub all_sub_statements: Vec<Rc<Statement<'a>>>,
}

impl<'a> Statement<'a> {
    pub fn new(node: &'a Tree, annotations: Vec<Annotation<'a>>) -> Rc<Self> {
        let sub_nodes = collect_sub_statement_nodes(node);
        let sub_statements: Vec<Rc<Statement<'a>>> = sub_nodes
            .into_iter()
            .map(|sub_node| Statement::new(sub_node, Vec::new()))
            .collect();
        let mut all_sub_statements: Vec<Rc<Statement<'a>>> = Vec::new();
        for sub_statement in &sub_statements {
            all_sub_statements.push(Rc::clone(sub_statement));
            all_sub_statements.extend(sub_statement.all_sub_statements.iter().cloned());
        }
        Rc::new(Self {
            lark_node: node,
            kind: node.rule.as_str(),
            annotations,
            sub_statements,
            all_sub_statements,
        })
    }
}

fn collect_sub_statement_nodes<'a>(node: &'a Tree) -> Vec<&'a Tree> {
    let mut nodes: Vec<&'a Tree> = Vec::new();
    match node.rule.as_str() {
        "class_def" => {
            // TODO: implemented in the reference as a no-op.
        }
        "property_body_def" => {
            // The reference raises NotImplementedError here; the class loader
            // skips property bodies before constructing statements.
        }
        "func_def" | "static_func_def" => {
            nodes.extend(node.children.iter().skip(1).filter_map(Node::tree_ref));
        }
        "abstract_func_def" => {
            // Abstract functions don't have a body, so no sub-statements.
        }
        "if_stmt" => {
            for branch in node.children.iter().filter_map(Node::tree_ref) {
                if branch.rule == "if_branch" || branch.rule == "elif_branch" {
                    nodes.extend(branch.children.iter().skip(1).filter_map(Node::tree_ref));
                } else {
                    nodes.extend(branch.children.iter().filter_map(Node::tree_ref));
                }
            }
        }
        "while_stmt" => {
            nodes.extend(node.children.iter().skip(1).filter_map(Node::tree_ref));
        }
        "for_stmt" => {
            nodes.extend(node.children.iter().skip(2).filter_map(Node::tree_ref));
        }
        "for_stmt_typed" => {
            nodes.extend(node.children.iter().skip(3).filter_map(Node::tree_ref));
        }
        "match_stmt" => {
            for branch in node.children.iter().filter_map(Node::tree_ref) {
                nodes.extend(branch.children.iter().skip(1).filter_map(Node::tree_ref));
            }
        }
        _ => {}
    }
    nodes
}

/// Abstract representation of a function parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub variadic: bool,
}

impl Parameter {
    pub fn new(parameter_node: &Tree) -> Self {
        if parameter_node.rule == "func_arg_variadic" {
            let name = parameter_node
                .children
                .first()
                .and_then(Node::tree_ref)
                .and_then(|inner| inner.children.first())
                .and_then(Node::token_ref)
                .map(|token| token.value.clone())
                .unwrap_or_default();
            Self {
                name,
                variadic: true,
            }
        } else {
            let name = parameter_node
                .children
                .first()
                .and_then(Node::token_ref)
                .map(|token| token.value.clone())
                .unwrap_or_default();
            Self {
                name,
                variadic: false,
            }
        }
    }
}

/// Abstract representation of a function.
#[derive(Debug)]
pub struct Function<'a> {
    pub statement: Rc<Statement<'a>>,
    pub name: String,
    pub parameters: Vec<Parameter>,
    pub all_statements: Vec<Rc<Statement<'a>>>,
}

impl<'a> Function<'a> {
    pub fn new(func_def: &'a Tree) -> Rc<Self> {
        let statement = Statement::new(func_def, Vec::new());
        let mut all_statements: Vec<Rc<Statement<'a>>> = Vec::new();
        all_statements.push(Rc::clone(&statement));
        all_statements.extend(statement.all_sub_statements.iter().cloned());

        let func_header = func_def.children.first().and_then(Node::tree_ref);
        let (name, parameters) = match func_header {
            Some(func_header) => {
                let name = find_name_token_among_children(func_header)
                    .map(|token| token.value.clone())
                    .unwrap_or_default();
                let parameters = match find_tree_among_children("func_args", func_header) {
                    Some(func_args) => func_args
                        .children
                        .iter()
                        .filter_map(Node::tree_ref)
                        .filter(|child| child.rule != "trailing_comma")
                        .map(Parameter::new)
                        .collect(),
                    None => Vec::new(),
                };
                (name, parameters)
            }
            None => (String::new(), Vec::new()),
        };

        Rc::new(Self {
            statement,
            name,
            parameters,
            all_statements,
        })
    }
}

impl<'a> Deref for Function<'a> {
    type Target = Statement<'a>;

    fn deref(&self) -> &Self::Target {
        &self.statement
    }
}

/// Abstract representation of a class. Since it contains sub-classes, it forms a tree.
#[derive(Debug)]
pub struct Class<'a> {
    pub lark_node: &'a Tree,
    pub name: Option<String>,
    pub sub_classes: Vec<Rc<Class<'a>>>,
    pub all_sub_classes: Vec<Rc<Class<'a>>>,
    pub functions: Vec<Rc<Function<'a>>>,
    pub all_functions: Vec<Rc<Function<'a>>>,
    pub statements: Vec<Rc<Statement<'a>>>,
}

impl<'a> Class<'a> {
    pub fn new(parse_tree: &'a Tree) -> Rc<Self> {
        let (name, offset) = if parse_tree.rule == "start" {
            (Some("global scope".to_string()), 0usize)
        } else if parse_tree.rule == "class_def" {
            let name = find_name_token_among_children(parse_tree).map(|token| token.value.clone());
            (name, 1usize)
        } else {
            panic!("Cannot load class from that node");
        };

        let mut class = Self {
            lark_node: parse_tree,
            name,
            sub_classes: Vec::new(),
            all_sub_classes: Vec::new(),
            functions: Vec::new(),
            all_functions: Vec::new(),
            statements: Vec::new(),
        };
        class.load_data_from_node_children(parse_tree, offset);
        Rc::new(class)
    }

    fn load_data_from_node_children(&mut self, node: &'a Tree, offset: usize) {
        let mut annotations: Vec<Annotation<'a>> = Vec::new();
        for child in node.children.iter().skip(offset) {
            let Some(stmt) = child.tree_ref() else {
                continue;
            };
            if stmt.rule == "annotation" && is_non_standalone_annotation(stmt) {
                annotations.push(Annotation::new(stmt));
                continue;
            }
            if stmt.rule == "property_body_def" {
                continue;
            }
            self.statements
                .push(Statement::new(stmt, std::mem::take(&mut annotations)));
            if stmt.rule == "class_def" {
                let sub_class = Class::new(stmt);
                self.sub_classes.push(Rc::clone(&sub_class));
                self.all_sub_classes.push(Rc::clone(&sub_class));
                self.all_sub_classes
                    .extend(sub_class.all_sub_classes.iter().cloned());
                self.all_functions
                    .extend(sub_class.all_functions.iter().cloned());
            }
            if stmt.rule == "func_def" || stmt.rule == "abstract_func_def" {
                let function = Function::new(stmt);
                self.functions.push(Rc::clone(&function));
                self.all_functions.push(function);
            }
        }
    }
}

/// Post-processed version of parse tree - more convenient representation
/// for further processing.
#[derive(Debug)]
pub struct AbstractSyntaxTree<'a> {
    pub root_class: Rc<Class<'a>>,
    pub all_classes: Vec<Rc<Class<'a>>>,
    pub all_functions: Vec<Rc<Function<'a>>>,
}

impl<'a> AbstractSyntaxTree<'a> {
    pub fn new(parse_tree: &'a Tree) -> Self {
        let root_class = Class::new(parse_tree);
        let mut all_classes = vec![Rc::clone(&root_class)];
        all_classes.extend(root_class.all_sub_classes.iter().cloned());
        let all_functions = root_class.all_functions.clone();
        Self {
            root_class,
            all_classes,
            all_functions,
        }
    }
}
