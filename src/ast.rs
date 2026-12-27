//! Generic parse tree matching the structure gdtoolkit's linter consumes.
//! Rule names follow gdtoolkit's `gdscript.lark` grammar.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: String,
    pub value: String,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl Token {
    pub fn new(kind: &str, value: impl Into<String>, line: usize, column: usize) -> Self {
        let value = value.into();
        // Most GDScript tokens cannot span lines; strings can, but callers that
        // need accurate end positions should set them explicitly.
        Self {
            kind: kind.to_string(),
            value,
            line,
            column,
            end_line: line,
            end_column: column,
        }
    }

    pub fn with_end(mut self, end_line: usize, end_column: usize) -> Self {
        self.end_line = end_line;
        self.end_column = end_column;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    pub rule: String,
    pub children: Vec<Node>,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Tree(Box<Tree>),
    Token(Token),
}

impl Node {
    pub fn tree(t: Tree) -> Self {
        Node::Tree(Box::new(t))
    }

    pub fn token(t: Token) -> Self {
        Node::Token(t)
    }

    pub fn is_tree(&self) -> bool {
        matches!(self, Node::Tree(_))
    }

    pub fn data(&self) -> Option<&str> {
        match self {
            Node::Tree(t) => Some(&t.rule),
            Node::Token(_) => None,
        }
    }

    pub fn children(&self) -> &[Node] {
        match self {
            Node::Tree(t) => &t.children,
            Node::Token(_) => &[],
        }
    }

    pub fn tree_ref(&self) -> Option<&Tree> {
        match self {
            Node::Tree(t) => Some(t),
            Node::Token(_) => None,
        }
    }

    pub fn token_ref(&self) -> Option<&Token> {
        match self {
            Node::Token(t) => Some(t),
            Node::Tree(_) => None,
        }
    }

    pub fn line(&self) -> usize {
        match self {
            Node::Tree(t) => t.line,
            Node::Token(t) => t.line,
        }
    }

    pub fn column(&self) -> usize {
        match self {
            Node::Tree(t) => t.column,
            Node::Token(t) => t.column,
        }
    }

    pub fn end_line(&self) -> usize {
        match self {
            Node::Tree(t) => t.end_line,
            Node::Token(t) => t.end_line,
        }
    }

    pub fn end_column(&self) -> usize {
        match self {
            Node::Tree(t) => t.end_column,
            Node::Token(t) => t.end_column,
        }
    }
}

impl Tree {
    pub fn new(rule: &str, children: Vec<Node>) -> Self {
        let (line, column, end_line, end_column) = span_of(&children);
        Self {
            rule: rule.to_string(),
            children,
            line,
            column,
            end_line,
            end_column,
        }
    }

    pub fn with_pos(
        rule: &str,
        children: Vec<Node>,
        line: usize,
        column: usize,
        end_line: usize,
        end_column: usize,
    ) -> Self {
        Self {
            rule: rule.to_string(),
            children,
            line,
            column,
            end_line,
            end_column,
        }
    }

    pub fn empty(rule: &str, line: usize, column: usize) -> Self {
        Self {
            rule: rule.to_string(),
            children: Vec::new(),
            line,
            column,
            end_line: line,
            end_column: column,
        }
    }

    /// Lark's `iter_subtrees()`: depth-first, bottom-up, matching Lark's
    /// breadth-first collection followed by reversing the list.
    pub fn iter_subtrees(&self) -> Vec<&Tree> {
        let mut subtrees: Vec<&Tree> = Vec::new();
        let mut queue: Vec<&Tree> = vec![self];
        let mut qi = 0;
        while qi < queue.len() {
            let subtree = queue[qi];
            qi += 1;
            subtrees.push(subtree);
            for child in subtree.children.iter().rev() {
                if let Node::Tree(t) = child {
                    queue.push(t.as_ref());
                }
            }
        }
        subtrees.reverse();
        subtrees
    }

    pub fn find_data(&self, rule: &str) -> Vec<&Tree> {
        self.iter_subtrees()
            .into_iter()
            .filter(|t| t.rule == rule)
            .collect()
    }

    pub fn find_pred(&self, pred: impl Fn(&Tree) -> bool) -> Vec<&Tree> {
        self.iter_subtrees()
            .into_iter()
            .filter(|t| pred(t))
            .collect()
    }

    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.pretty_into(&mut out, 0);
        out
    }

    fn pretty_into(&self, out: &mut String, indent: usize) {
        out.push_str(&"  ".repeat(indent));
        out.push_str(&self.rule);
        if self.children.is_empty() {
            out.push('\n');
            return;
        }
        let only_tokens = self.children.iter().all(|c| c.token_ref().is_some());
        if only_tokens {
            for child in &self.children {
                if let Node::Token(t) = child {
                    out.push('\t');
                    out.push_str(&t.value);
                }
            }
            out.push('\n');
            return;
        }
        out.push('\n');
        for child in &self.children {
            match child {
                Node::Tree(t) => t.pretty_into(out, indent + 1),
                Node::Token(t) => {
                    out.push_str(&"  ".repeat(indent + 1));
                    out.push_str(&t.value);
                    out.push('\n');
                }
            }
        }
    }
}

fn span_of(children: &[Node]) -> (usize, usize, usize, usize) {
    if children.is_empty() {
        return (1, 1, 1, 1);
    }
    let first = &children[0];
    let last = children.last().unwrap();
    (
        first.line(),
        first.column(),
        last.end_line(),
        last.end_column(),
    )
}

/// Find a direct child token whose kind is NAME, GET, or SET.
pub fn find_name_token_among_children(tree: &Tree) -> Option<&Token> {
    tree.children.iter().find_map(|child| match child {
        Node::Token(t) if t.kind == "NAME" || t.kind == "GET" || t.kind == "SET" => Some(t),
        _ => None,
    })
}

pub fn find_tree_among_children<'a>(name: &str, tree: &'a Tree) -> Option<&'a Tree> {
    tree.children.iter().find_map(|child| match child {
        Node::Tree(t) if t.rule == name => Some(t.as_ref()),
        _ => None,
    })
}
