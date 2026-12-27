//! Recursive-descent parser producing Lark-compatible gdtoolkit parse trees.

use crate::ast::{Node, Token, Tree};
use crate::lexer;

#[derive(Clone, Debug)]
pub struct ParseError {
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.line, self.column) {
            (Some(l), Some(c)) => write!(f, "{} (at {}:{})", self.message, l, c),
            _ => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for ParseError {}

type PResult<T> = Result<T, ParseError>;

pub fn parse(code: &str) -> Result<Tree, ParseError> {
    let mut adjusted = String::with_capacity(code.len() + 1);
    adjusted.push_str(code);
    adjusted.push('\n');
    let tokens = lexer::lex(&adjusted).map_err(|e| ParseError {
        message: e.message,
        line: Some(e.line),
        column: Some(e.column),
    })?;
    let mut p = Parser::new(&adjusted, tokens);
    p.parse_start()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Class,
    Function,
}

// Expression precedence levels
const PREC_AS: u8 = 0;
const PREC_TERNARY: u8 = 1;
const PREC_OR: u8 = 2;
const PREC_AND: u8 = 3;
const PREC_NOT: u8 = 4;
const PREC_CONTENT: u8 = 5;
const PREC_COMPARISON: u8 = 6;
const PREC_BITW_OR: u8 = 7;
const PREC_BITW_XOR: u8 = 8;
const PREC_BITW_AND: u8 = 9;
const PREC_SHIFT: u8 = 10;
const PREC_ARITH: u8 = 11;
const PREC_MDR: u8 = 12;
const PREC_NEG: u8 = 13;
const PREC_BITW_NOT: u8 = 14;
const PREC_POW: u8 = 15;
const PREC_TYPE_TEST: u8 = 16;

// Pattern precedence levels
const PP_TERNARY: u8 = 1;
const PP_OR: u8 = 2;
const PP_AND: u8 = 3;
const PP_NOT: u8 = 4;
const PP_COMP: u8 = 5;
const PP_BITW_OR: u8 = 6;
const PP_BITW_XOR: u8 = 7;
const PP_BITW_AND: u8 = 8;
const PP_SHIFT: u8 = 9;
const PP_ARITH: u8 = 10;
const PP_MDR: u8 = 11;
const PP_NEG: u8 = 12;
const PP_TILDE: u8 = 13;

fn token_node(t: Token) -> Node {
    Node::Token(t)
}

fn tree_node(t: Tree) -> Node {
    Node::tree(t)
}

fn empty_tree_at(rule: &str, start: &Token, end: &Token) -> Tree {
    Tree::with_pos(
        rule,
        vec![],
        start.line,
        start.column,
        end.end_line,
        end.end_column,
    )
}

fn empty_tree_tok(rule: &str, tok: &Token) -> Tree {
    Tree::with_pos(
        rule,
        vec![],
        tok.line,
        tok.column,
        tok.end_line,
        tok.end_column,
    )
}

fn node_line(n: &Node) -> usize {
    n.line()
}
fn node_col(n: &Node) -> usize {
    n.column()
}
fn node_end_line(n: &Node) -> usize {
    n.end_line()
}
fn node_end_col(n: &Node) -> usize {
    n.end_column()
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    line_starts: Vec<usize>,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, tokens: Vec<Token>) -> Self {
        let mut line_starts = vec![0usize];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Self {
            src,
            tokens,
            pos: 0,
            line_starts,
        }
    }

    fn slice_pos(&self, line: usize, col: usize, end_line: usize, end_col: usize) -> String {
        let byte_of = |l: usize, c: usize| -> Option<usize> {
            if l == 0 || l > self.line_starts.len() {
                return None;
            }
            let start = self.line_starts[l - 1];
            let end = if l < self.line_starts.len() {
                self.line_starts[l]
            } else {
                self.src.len()
            };
            let line_text = &self.src[start..end];
            let mut cur_col = 1usize;
            for (idx, _) in line_text.char_indices() {
                if cur_col == c {
                    return Some(start + idx);
                }
                cur_col += 1;
            }
            if cur_col == c {
                // one past end of line (shouldn't normally happen)
                let mut stop = end;
                while stop > start && self.src.as_bytes()[stop - 1] == b'\n' {
                    stop -= 1;
                }
                return Some(stop);
            }
            None
        };
        let (Some(s), Some(e)) = (byte_of(line, col), byte_of(end_line, end_col)) else {
            return String::new();
        };
        if s <= e && e <= self.src.len() {
            self.src[s..e].to_string()
        } else {
            String::new()
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_cloned(&self) -> Option<Token> {
        self.tokens.get(self.pos).cloned()
    }

    fn peek_nth(&self, n: usize) -> Option<&Token> {
        self.tokens.get(self.pos + n)
    }

    fn at_eof(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn at_kind(&self, kind: &str) -> bool {
        self.peek().map(|t| t.kind == kind).unwrap_or(false)
    }

    fn advance(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        self.pos += 1;
        t
    }

    fn expect_kind(&mut self, kind: &str) -> PResult<Token> {
        if self.at_kind(kind) {
            Ok(self.advance())
        } else {
            self.err(format!("Expected {}", kind))
        }
    }

    fn is_keyword_kind(kind: &str) -> bool {
        matches!(
            kind,
            "PASS"
                | "ENUM"
                | "SIGNAL"
                | "EXTENDS"
                | "CLASS_NAME"
                | "CLASS"
                | "STATIC"
                | "VAR"
                | "CONST"
                | "FUNC"
                | "BREAK"
                | "BREAKPOINT"
                | "CONTINUE"
                | "RETURN"
                | "IF"
                | "ELIF"
                | "ELSE"
                | "WHILE"
                | "FOR"
                | "IN"
                | "MATCH"
                | "WHEN"
                | "NOT"
                | "AND"
                | "OR"
                | "AS"
                | "IS"
                | "AWAIT"
        )
    }

    fn expect_name(&mut self) -> PResult<Token> {
        if self.at_kind("NAME") {
            return Ok(self.advance());
        }
        if let Some(t) = self.peek() {
            if Self::is_keyword_kind(&t.kind) {
                let mut tok = self.advance();
                tok.kind = "NAME".to_string();
                return Ok(tok);
            }
        }
        self.err("Expected NAME")
    }

    fn err<T>(&self, msg: impl Into<String>) -> PResult<T> {
        let (line, column) = match self.peek() {
            Some(t) => (t.line, t.column),
            None => (
                self.tokens.last().map(|t| t.line).unwrap_or(1),
                self.tokens.last().map(|t| t.column).unwrap_or(1),
            ),
        };
        Err(ParseError {
            message: msg.into(),
            line: Some(line),
            column: Some(column),
        })
    }

    fn skip_nl(&mut self) {
        while self.at_kind("_NL") {
            self.pos += 1;
        }
    }

    fn next_non_nl_pos(&self) -> usize {
        let mut i = self.pos;
        while self.tokens.get(i).map(|t| t.kind == "_NL").unwrap_or(false) {
            i += 1;
        }
        i
    }

    fn at_line_end(&self) -> bool {
        self.at_eof() || self.at_kind("_NL") || self.at_kind("_DEDENT")
    }

    fn is_get_set_name(t: &Token) -> bool {
        t.kind == "NAME" && (t.value == "get" || t.value == "set")
    }

    fn is_plain_string_token(t: &Token) -> bool {
        matches!(t.kind.as_str(), "REGULAR_STRING" | "LONG_STRING")
    }

    fn make_string_node(&self, tok: Token) -> Node {
        let rule = if tok.kind.contains("RSTRING") {
            "rstring"
        } else {
            "string"
        };
        let tree = Tree::with_pos(
            rule,
            vec![Node::Token(tok.clone())],
            tok.line,
            tok.column,
            tok.end_line,
            tok.end_column,
        );
        Node::tree(tree)
    }

    // ---------------------------------------------------------------------
    // Top-level / block / statement structure
    // ---------------------------------------------------------------------

    fn parse_start(&mut self) -> PResult<Tree> {
        let end_pos = self
            .tokens
            .last()
            .map(|t| (t.end_line, t.end_column))
            .unwrap_or((1, 1));
        let children = self.parse_block(Scope::Class, false)?;
        if !self.at_eof() {
            return self.err("Unexpected token at end of file");
        }
        Ok(Tree::with_pos(
            "start", children, 1, 1, end_pos.0, end_pos.1,
        ))
    }

    fn parse_block(&mut self, scope: Scope, stop_at_dedent: bool) -> PResult<Vec<Node>> {
        let mut out = Vec::new();
        loop {
            self.skip_nl();
            if stop_at_dedent && self.at_kind("_DEDENT") {
                break;
            }
            if self.at_eof() {
                break;
            }
            if self.at_kind("_DEDENT") {
                if stop_at_dedent {
                    break;
                }
                return self.err("Unexpected dedent");
            }
            if scope == Scope::Class && self.at_kind("_INDENT") {
                out.push(tree_node(self.parse_property_body_def()?));
                continue;
            }
            let nodes = self.parse_statement_line(scope)?;
            out.extend(nodes);
        }
        Ok(out)
    }

    fn is_compound_start(&self, scope: Scope) -> bool {
        match scope {
            Scope::Class => {
                self.at_kind("CLASS")
                    || self.at_kind("FUNC")
                    || (self.at_kind("STATIC")
                        && self.peek_nth(1).map(|t| t.kind == "FUNC").unwrap_or(false))
            }
            Scope::Function => {
                self.at_kind("IF")
                    || self.at_kind("WHILE")
                    || self.at_kind("FOR")
                    || self.at_kind("MATCH")
            }
        }
    }

    fn parse_statement_line(&mut self, scope: Scope) -> PResult<Vec<Node>> {
        let mut out = Vec::new();
        while self.at_kind("AT") {
            out.push(tree_node(self.parse_annotation()?));
        }
        if self.at_line_end() {
            if out.is_empty() {
                return self.err("Expected statement");
            }
            return Ok(out);
        }
        if self.is_compound_start(scope) {
            let node = self.parse_compound_stmt(scope)?;
            out.push(tree_node(node));
            if !self.at_line_end() {
                return self.err("Unexpected token after compound statement");
            }
            return Ok(out);
        }
        loop {
            let stmt = self.parse_simple_stmt(scope)?;
            out.push(tree_node(stmt));
            if self.at_kind("SEMICOLON") {
                self.advance();
                if self.at_line_end() {
                    break;
                }
                while self.at_kind("AT") {
                    out.push(tree_node(self.parse_annotation()?));
                }
                if self.at_line_end() {
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        if !self.at_line_end() {
            return self.err("Expected end of line");
        }
        Ok(out)
    }

    fn parse_suite(&mut self, scope: Scope) -> PResult<Vec<Node>> {
        if self.at_kind("_NL") {
            self.skip_nl();
            if !self.at_kind("_INDENT") {
                return self.err("Expected indented block");
            }
            self.advance();
            let children = self.parse_block(scope, true)?;
            if !self.at_kind("_DEDENT") {
                return self.err("Expected dedent");
            }
            self.advance();
            if children.is_empty() {
                return self.err("Empty block");
            }
            Ok(children)
        } else {
            let nodes = self.parse_statement_line(scope)?;
            if nodes.is_empty() {
                return self.err("Expected statement");
            }
            Ok(nodes)
        }
    }

    // ---------------------------------------------------------------------
    // Annotations
    // ---------------------------------------------------------------------

    fn parse_annotation(&mut self) -> PResult<Tree> {
        let at = self.expect_kind("AT")?;
        let name = self.expect_name()?;
        let mut children = vec![token_node(name.clone())];
        let mut end_line = name.end_line;
        let mut end_col = name.end_column;
        if self.at_kind("LPAR") {
            let args = self.parse_annotation_args()?;
            end_line = args.end_line;
            end_col = args.end_column;
            children.push(tree_node(args));
        }
        Ok(Tree::with_pos(
            "annotation",
            children,
            at.line,
            at.column,
            end_line,
            end_col,
        ))
    }

    fn parse_annotation_args(&mut self) -> PResult<Tree> {
        let open = self.expect_kind("LPAR")?;
        let mut children = Vec::new();
        if self.at_kind("RPAR") {
            let close = self.advance();
            return Ok(empty_tree_at("annotation_args", &open, &close));
        }
        loop {
            let arg = self.parse_expr_prec(0, false)?;
            children.push(arg);
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RPAR") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RPAR")?;
        Ok(Tree::with_pos(
            "annotation_args",
            children,
            open.line,
            open.column,
            close.end_line,
            close.end_column,
        ))
    }

    // ---------------------------------------------------------------------
    // Simple statements
    // ---------------------------------------------------------------------

    fn starts_expression(t: &Token) -> bool {
        matches!(
            t.kind.as_str(),
            "NAME"
                | "NUMBER"
                | "HEX"
                | "BIN"
                | "REGULAR_STRING"
                | "LONG_STRING"
                | "REGULAR_RSTRING"
                | "LONG_RSTRING"
                | "LPAR"
                | "LSQB"
                | "LBRACE"
                | "MINUS"
                | "PLUS"
                | "TILDE"
                | "NOT"
                | "BANG"
                | "AWAIT"
                | "DOLLAR"
                | "PERCENT"
                | "CIRCUMFLEX"
                | "AMPERSAND"
                | "FUNC"
        )
    }

    fn parse_simple_stmt(&mut self, scope: Scope) -> PResult<Tree> {
        match scope {
            Scope::Class => self.parse_simple_class_stmt(),
            Scope::Function => self.parse_simple_func_stmt(),
        }
    }

    fn parse_simple_class_stmt(&mut self) -> PResult<Tree> {
        if self.at_kind("PASS") {
            let t = self.advance();
            return Ok(empty_tree_tok("pass_stmt", &t));
        }
        if self.at_kind("ENUM") {
            return self.parse_enum_stmt();
        }
        if self.at_kind("SIGNAL") {
            return self.parse_signal_stmt();
        }
        if self.at_kind("EXTENDS") {
            return self.parse_extends_stmt();
        }
        if self.at_kind("CLASS_NAME") {
            return self.parse_classname_stmt();
        }
        if self.at_kind("VAR") {
            return self.parse_class_var_stmt();
        }
        if self.at_kind("STATIC") {
            let st = self.expect_kind("STATIC")?;
            if !self.at_kind("VAR") {
                return self.err("Expected 'var' after 'static'");
            }
            let inner = self.parse_class_var_stmt()?;
            return Ok(Tree::with_pos(
                "static_class_var_stmt",
                vec![tree_node(inner.clone())],
                st.line,
                st.column,
                inner.end_line,
                inner.end_column,
            ));
        }
        if self.at_kind("CONST") {
            return self.parse_const_stmt();
        }
        if let Some(t) = self.peek() {
            if t.kind == "REGULAR_STRING" || t.kind == "LONG_STRING" {
                let tok = self.advance();
                let s = self.make_string_node(tok.clone());
                return Ok(Tree::with_pos(
                    "docstr_stmt",
                    vec![s],
                    tok.line,
                    tok.column,
                    tok.end_line,
                    tok.end_column,
                ));
            }
        }
        self.err("Expected class statement")
    }

    fn parse_simple_func_stmt(&mut self) -> PResult<Tree> {
        if self.at_kind("PASS") {
            let t = self.advance();
            return Ok(empty_tree_tok("pass_stmt", &t));
        }
        if self.at_kind("RETURN") {
            return self.parse_return_stmt();
        }
        if self.at_kind("VAR") {
            return self.parse_func_var_stmt();
        }
        if self.at_kind("BREAK") {
            let t = self.advance();
            return Ok(empty_tree_tok("break_stmt", &t));
        }
        if self.at_kind("BREAKPOINT") {
            let t = self.advance();
            return Ok(empty_tree_tok("breakpoint_stmt", &t));
        }
        if self.at_kind("CONTINUE") {
            let t = self.advance();
            return Ok(empty_tree_tok("continue_stmt", &t));
        }
        if self.at_kind("CONST") {
            return self.parse_const_stmt();
        }
        // expression statement
        let expr = self.parse_expr_tree()?;
        Ok(Tree::with_pos(
            "expr_stmt",
            vec![tree_node(expr.clone())],
            expr.line,
            expr.column,
            expr.end_line,
            expr.end_column,
        ))
    }

    fn parse_return_stmt(&mut self) -> PResult<Tree> {
        let ret = self.expect_kind("RETURN")?;
        let has_expr = self
            .peek()
            .map(|t| Self::starts_expression(t))
            .unwrap_or(false);
        if has_expr {
            let expr = self.parse_expr_tree()?;
            let end_line = expr.end_line;
            let end_col = expr.end_column;
            Ok(Tree::with_pos(
                "return_stmt",
                vec![tree_node(expr)],
                ret.line,
                ret.column,
                end_line,
                end_col,
            ))
        } else {
            Ok(empty_tree_tok("return_stmt", &ret))
        }
    }

    fn parse_func_var_stmt(&mut self) -> PResult<Tree> {
        let var = self.expect_kind("VAR")?;
        let name = self.expect_name()?;
        let mut rule = "func_var_empty";
        let mut children: Vec<Node> = vec![token_node(name.clone())];
        if self.at_kind("COLON") {
            self.advance();
            if self.at_kind("EQUAL") {
                self.advance();
                let expr = self.parse_expr_tree()?;
                rule = "func_var_inf";
                children.push(tree_node(expr));
            } else {
                let th = self.parse_type_hint()?;
                children.push(token_node(th));
                if self.at_kind("EQUAL") {
                    self.advance();
                    let expr = self.parse_expr_tree()?;
                    rule = "func_var_typed_assgnd";
                    children.push(tree_node(expr));
                } else {
                    rule = "func_var_typed";
                }
            }
        } else if self.at_kind("EQUAL") {
            self.advance();
            let expr = self.parse_expr_tree()?;
            rule = "func_var_assigned";
            children.push(tree_node(expr));
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        let variant = Tree::with_pos(rule, children, var.line, var.column, end_line, end_col);
        Ok(Tree::with_pos(
            "func_var_stmt",
            vec![tree_node(variant)],
            var.line,
            var.column,
            end_line,
            end_col,
        ))
    }

    fn parse_class_var_stmt(&mut self) -> PResult<Tree> {
        let var = self.expect_kind("VAR")?;
        let name = self.expect_name()?;
        let mut rule = "class_var_empty";
        let mut children: Vec<Node> = vec![token_node(name.clone())];
        if self.at_kind("EQUAL") {
            self.advance();
            let expr = self.parse_expr_tree()?;
            rule = "class_var_assigned";
            children.push(tree_node(expr));
            if self.at_kind("COLON") {
                let colon = self.advance();
                let inline = self.parse_inline_property_body_after_colon(&colon)?;
                children.push(tree_node(inline));
            }
        } else if self.at_kind("COLON") {
            let colon = self.advance();
            if self.at_kind("EQUAL") {
                self.advance();
                let expr = self.parse_expr_tree()?;
                rule = "class_var_inf";
                children.push(tree_node(expr));
                if self.at_kind("COLON") {
                    let c2 = self.advance();
                    let inline = self.parse_inline_property_body_after_colon(&c2)?;
                    children.push(tree_node(inline));
                }
            } else if self.peek().map(Self::is_get_set_name).unwrap_or(false) {
                let inline = self.parse_inline_property_body_after_colon(&colon)?;
                rule = "class_var_empty";
                children.push(tree_node(inline));
            } else if self.at_line_end() || self.at_eof() {
                let inline = empty_tree_tok("inline_property_body", &colon);
                rule = "class_var_empty";
                children.push(tree_node(inline));
            } else if self.at_kind("_INDENT") {
                let inline = empty_tree_tok("inline_property_body", &colon);
                rule = "class_var_empty";
                children.push(tree_node(inline));
            } else {
                let th = self.parse_type_hint()?;
                children.push(token_node(th));
                if self.at_kind("EQUAL") {
                    self.advance();
                    let expr = self.parse_expr_tree()?;
                    rule = "class_var_typed_assgnd";
                    children.push(tree_node(expr));
                    if self.at_kind("COLON") {
                        let c2 = self.advance();
                        let inline = self.parse_inline_property_body_after_colon(&c2)?;
                        children.push(tree_node(inline));
                    }
                } else if self.at_kind("COLON") {
                    let c2 = self.advance();
                    let inline = self.parse_inline_property_body_after_colon(&c2)?;
                    rule = "class_var_typed";
                    children.push(tree_node(inline));
                } else {
                    rule = "class_var_typed";
                }
            }
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        let variant = Tree::with_pos(rule, children, var.line, var.column, end_line, end_col);
        Ok(Tree::with_pos(
            "class_var_stmt",
            vec![tree_node(variant)],
            var.line,
            var.column,
            end_line,
            end_col,
        ))
    }

    fn parse_property_delegate(&mut self) -> PResult<Tree> {
        let t = self.expect_name()?;
        if t.value != "get" && t.value != "set" {
            return self.err("Expected 'get' or 'set'");
        }
        let is_set = t.value == "set";
        let kw_kind = if is_set { "SET" } else { "GET" };
        let kw = Token {
            kind: kw_kind.to_string(),
            value: t.value.clone(),
            line: t.line,
            column: t.column,
            end_line: t.end_line,
            end_column: t.end_column,
        };
        let eq = self.expect_kind("EQUAL")?;
        let name = self.expect_name()?;
        let rule = if is_set {
            "property_delegate_set"
        } else {
            "property_delegate_get"
        };
        Ok(Tree::with_pos(
            rule,
            vec![token_node(kw), token_node(eq), token_node(name.clone())],
            t.line,
            t.column,
            name.end_line,
            name.end_column,
        ))
    }

    /// Parse the body of `inline_property_body` after its `:` token has been consumed.
    fn parse_inline_property_body_after_colon(&mut self, colon: &Token) -> PResult<Tree> {
        let mut children = Vec::new();
        if self.peek().map(Self::is_get_set_name).unwrap_or(false) {
            // parse one or two delegates
            let first = self.parse_property_delegate()?;
            let mut end_line = first.end_line;
            let mut end_col = first.end_column;
            children.push(tree_node(first));
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.peek().map(Self::is_get_set_name).unwrap_or(false) {
                    let second = self.parse_property_delegate()?;
                    end_line = second.end_line;
                    end_col = second.end_column;
                    children.push(tree_node(second));
                } else {
                    let _ = comma;
                    return self.err("Expected get/set after ','");
                }
            }
            Ok(Tree::with_pos(
                "inline_property_body",
                children,
                colon.line,
                colon.column,
                end_line,
                end_col,
            ))
        } else {
            Ok(empty_tree_tok("inline_property_body", colon))
        }
    }

    fn parse_const_stmt(&mut self) -> PResult<Tree> {
        let cst = self.expect_kind("CONST")?;
        let name = self.expect_name()?;
        let rule;
        let mut children: Vec<Node> = vec![token_node(name.clone())];
        if self.at_kind("COLON") {
            self.advance();
            if self.at_kind("EQUAL") {
                self.advance();
                let expr = self.parse_expr_tree()?;
                rule = "const_inf";
                children.push(tree_node(expr));
            } else {
                let th = self.parse_type_hint()?;
                children.push(token_node(th));
                self.expect_kind("EQUAL")?;
                let expr = self.parse_expr_tree()?;
                rule = "const_typed_assigned";
                children.push(tree_node(expr));
            }
        } else {
            self.expect_kind("EQUAL")?;
            let expr = self.parse_expr_tree()?;
            rule = "const_assigned";
            children.push(tree_node(expr));
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        let variant = Tree::with_pos(rule, children, cst.line, cst.column, end_line, end_col);
        Ok(Tree::with_pos(
            "const_stmt",
            vec![tree_node(variant)],
            cst.line,
            cst.column,
            end_line,
            end_col,
        ))
    }

    fn parse_enum_stmt(&mut self) -> PResult<Tree> {
        let en = self.expect_kind("ENUM")?;
        let named = if self.at_kind("NAME") {
            let n = self.advance();
            self.skip_nl();
            Some(n)
        } else {
            None
        };
        let body = self.parse_enum_body()?;
        let body_end_line = body.end_line;
        let body_end_col = body.end_column;
        let (inner_rule, inner_children) = if let Some(name) = named {
            ("enum_named", vec![token_node(name), tree_node(body)])
        } else {
            ("enum_regular", vec![tree_node(body)])
        };
        let inner = Tree::with_pos(
            inner_rule,
            inner_children,
            en.line,
            en.column,
            body_end_line,
            body_end_col,
        );
        Ok(Tree::with_pos(
            "enum_stmt",
            vec![tree_node(inner)],
            en.line,
            en.column,
            body_end_line,
            body_end_col,
        ))
    }

    fn parse_enum_body(&mut self) -> PResult<Tree> {
        let open = self.expect_kind("LBRACE")?;
        let mut children = Vec::new();
        if self.at_kind("RBRACE") {
            let close = self.advance();
            return Ok(empty_tree_at("enum_body", &open, &close));
        }
        loop {
            let name = self.expect_name()?;
            let mut elem_children = vec![token_node(name.clone())];
            let mut end_line = name.end_line;
            let mut end_col = name.end_column;
            if self.at_kind("EQUAL") {
                self.advance();
                let value = self.parse_expr_prec(0, false)?;
                end_line = node_end_line(&value);
                end_col = node_end_col(&value);
                elem_children.push(value);
            }
            children.push(tree_node(Tree::with_pos(
                "enum_element",
                elem_children,
                name.line,
                name.column,
                end_line,
                end_col,
            )));
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RBRACE") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RBRACE")?;
        Ok(Tree::with_pos(
            "enum_body",
            children,
            open.line,
            open.column,
            close.end_line,
            close.end_column,
        ))
    }

    fn parse_signal_stmt(&mut self) -> PResult<Tree> {
        let sig = self.expect_kind("SIGNAL")?;
        let name = self.expect_name()?;
        let mut children = vec![token_node(name.clone())];
        let mut end_line = name.end_line;
        let mut end_col = name.end_column;
        if self.at_kind("LPAR") {
            let args = self.parse_signal_args()?;
            end_line = args.end_line;
            end_col = args.end_column;
            children.push(tree_node(args));
        }
        Ok(Tree::with_pos(
            "signal_stmt",
            children,
            sig.line,
            sig.column,
            end_line,
            end_col,
        ))
    }

    fn parse_signal_args(&mut self) -> PResult<Tree> {
        let open = self.expect_kind("LPAR")?;
        let mut children = Vec::new();
        if self.at_kind("RPAR") {
            let close = self.advance();
            return Ok(empty_tree_at("signal_args", &open, &close));
        }
        loop {
            let name = self.expect_name()?;
            let mut end_line = name.end_line;
            let mut end_col = name.end_column;
            let arg = if self.at_kind("COLON") {
                self.advance();
                let th = self.parse_type_hint()?;
                end_line = th.end_line;
                end_col = th.end_column;
                Tree::with_pos(
                    "signal_arg_typed",
                    vec![token_node(name.clone()), token_node(th)],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                )
            } else {
                Tree::with_pos(
                    "signal_arg_regular",
                    vec![token_node(name.clone())],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                )
            };
            children.push(tree_node(arg));
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RPAR") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RPAR")?;
        Ok(Tree::with_pos(
            "signal_args",
            children,
            open.line,
            open.column,
            close.end_line,
            close.end_column,
        ))
    }

    fn parse_extends_stmt(&mut self) -> PResult<Tree> {
        let ext = self.expect_kind("EXTENDS")?;
        let mut children = Vec::new();
        if let Some(t) = self.peek() {
            if Self::is_plain_string_token(t) {
                let st = self.advance();
                children.push(self.make_string_node(st));
            } else if t.kind == "NAME" {
                let n = self.advance();
                children.push(token_node(n));
            } else {
                return self.err("Expected type name or string after extends");
            }
        } else {
            return self.err("Expected type name or string after extends");
        }
        while self.at_kind("DOT") {
            self.advance();
            let n = self.expect_name()?;
            children.push(token_node(n));
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "extends_stmt",
            children,
            ext.line,
            ext.column,
            end_line,
            end_col,
        ))
    }

    fn parse_classname_stmt(&mut self) -> PResult<Tree> {
        let kw = self.expect_kind("CLASS_NAME")?;
        let name = self.expect_name()?;
        if self.at_kind("EXTENDS") {
            let ext = self.advance();
            let mut children = vec![
                token_node(kw.clone()),
                token_node(name.clone()),
                token_node(ext),
            ];
            if let Some(t) = self.peek() {
                if Self::is_plain_string_token(t) {
                    let st = self.advance();
                    children.push(self.make_string_node(st));
                } else if t.kind == "NAME" {
                    let n = self.advance();
                    children.push(token_node(n));
                } else {
                    return self.err("Expected type name or string after extends");
                }
            } else {
                return self.err("Expected type name or string after extends");
            }
            while self.at_kind("DOT") {
                self.advance();
                let n = self.expect_name()?;
                children.push(token_node(n));
            }
            let end_line = children.last().unwrap().end_line();
            let end_col = children.last().unwrap().end_column();
            Ok(Tree::with_pos(
                "classname_extends_stmt",
                children,
                kw.line,
                kw.column,
                end_line,
                end_col,
            ))
        } else {
            Ok(Tree::with_pos(
                "classname_stmt",
                vec![token_node(name.clone())],
                kw.line,
                kw.column,
                name.end_line,
                name.end_column,
            ))
        }
    }

    // ---------------------------------------------------------------------
    // Compound statements
    // ---------------------------------------------------------------------

    fn parse_compound_stmt(&mut self, scope: Scope) -> PResult<Tree> {
        match scope {
            Scope::Class => {
                if self.at_kind("CLASS") {
                    self.parse_class_def()
                } else if self.at_kind("FUNC") {
                    self.parse_func_def()
                } else if self.at_kind("STATIC") {
                    let st = self.expect_kind("STATIC")?;
                    if self.at_kind("FUNC") {
                        let inner = self.parse_func_def()?;
                        Ok(Tree::with_pos(
                            "static_func_def",
                            vec![tree_node(inner.clone())],
                            st.line,
                            st.column,
                            inner.end_line,
                            inner.end_column,
                        ))
                    } else {
                        self.err("Expected 'func' after 'static'")
                    }
                } else {
                    self.err("Expected compound class statement")
                }
            }
            Scope::Function => {
                if self.at_kind("IF") {
                    self.parse_if_stmt()
                } else if self.at_kind("WHILE") {
                    self.parse_while_stmt()
                } else if self.at_kind("FOR") {
                    self.parse_for_stmt()
                } else if self.at_kind("MATCH") {
                    self.parse_match_stmt()
                } else {
                    self.err("Expected compound statement")
                }
            }
        }
    }

    fn parse_class_def(&mut self) -> PResult<Tree> {
        let cls = self.expect_kind("CLASS")?;
        let name = self.expect_name()?;
        let mut children = vec![token_node(name.clone())];
        if self.at_kind("EXTENDS") {
            let ext = self.parse_extends_stmt()?;
            children.push(tree_node(ext));
        }
        self.expect_kind("COLON")?;
        let body = self.parse_suite(Scope::Class)?;
        children.extend(body);
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "class_def",
            children,
            cls.line,
            cls.column,
            end_line,
            end_col,
        ))
    }

    fn parse_func_def(&mut self) -> PResult<Tree> {
        let func = self.expect_kind("FUNC")?;
        let name = self.expect_name()?;
        let args = self.parse_func_args()?;
        let args_end_line = args.end_line;
        let args_end_col = args.end_column;
        let mut header_children = vec![token_node(name.clone()), tree_node(args)];
        let mut header_end_line = args_end_line;
        let mut header_end_col = args_end_col;
        if self.at_kind("ARROW") {
            self.advance();
            let th = self.parse_type_hint()?;
            header_end_line = th.end_line;
            header_end_col = th.end_column;
            header_children.push(token_node(th));
        }
        if self.at_kind("COLON") {
            let colon = self.advance();
            let header = Tree::with_pos(
                "func_header",
                header_children,
                func.line,
                func.column,
                colon.end_line,
                colon.end_column,
            );
            let mut children = vec![tree_node(header)];
            let body = self.parse_suite(Scope::Function)?;
            children.extend(body);
            let end_line = children.last().unwrap().end_line();
            let end_col = children.last().unwrap().end_column();
            Ok(Tree::with_pos(
                "func_def",
                children,
                func.line,
                func.column,
                end_line,
                end_col,
            ))
        } else {
            let header = Tree::with_pos(
                "abstract_func_header",
                header_children,
                func.line,
                func.column,
                header_end_line,
                header_end_col,
            );
            Ok(Tree::with_pos(
                "abstract_func_def",
                vec![tree_node(header)],
                func.line,
                func.column,
                header_end_line,
                header_end_col,
            ))
        }
    }

    fn parse_func_args(&mut self) -> PResult<Tree> {
        let open = self.expect_kind("LPAR")?;
        let mut children = Vec::new();
        let mut seen_variadic = false;
        if self.at_kind("RPAR") {
            let close = self.advance();
            return Ok(empty_tree_at("func_args", &open, &close));
        }
        loop {
            if self.at_kind("RPAR") {
                return self.err("Unexpected ')' in argument list");
            }
            let (arg, variadic) = self.parse_func_arg()?;
            if seen_variadic {
                return self.err("Variadic argument must be last");
            }
            if variadic {
                seen_variadic = true;
            }
            children.push(tree_node(arg));
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RPAR") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                if seen_variadic {
                    return self.err("Variadic argument must be last");
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RPAR")?;
        Ok(Tree::with_pos(
            "func_args",
            children,
            open.line,
            open.column,
            close.end_line,
            close.end_column,
        ))
    }

    /// Returns (arg tree, is_variadic)
    fn parse_func_arg(&mut self) -> PResult<(Tree, bool)> {
        if self.at_kind("ELLIPSIS") {
            let ell = self.advance();
            let name = self.expect_name()?;
            let mut end_line = name.end_line;
            let mut end_col = name.end_column;
            let inner = if self.at_kind("COLON") {
                self.advance();
                if self.at_kind("EQUAL") {
                    return self.err("Variadic argument cannot have a default value");
                }
                let th = self.parse_type_hint()?;
                if self.at_kind("EQUAL") {
                    return self.err("Variadic argument cannot have a default value");
                }
                end_line = th.end_line;
                end_col = th.end_column;
                Tree::with_pos(
                    "func_arg_typed",
                    vec![token_node(name.clone()), token_node(th)],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                )
            } else {
                if self.at_kind("EQUAL") {
                    return self.err("Variadic argument cannot have a default value");
                }
                Tree::with_pos(
                    "func_arg_regular",
                    vec![token_node(name.clone())],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                )
            };
            let inner_end_line = inner.end_line;
            let inner_end_col = inner.end_column;
            let _ = end_line;
            let _ = end_col;
            let variadic = Tree::with_pos(
                "func_arg_variadic",
                vec![tree_node(inner)],
                ell.line,
                ell.column,
                inner_end_line,
                inner_end_col,
            );
            Ok((variadic, true))
        } else {
            let name = self.expect_name()?;
            if self.at_kind("COLON") {
                self.advance();
                if self.at_kind("EQUAL") {
                    self.advance();
                    let expr = self.parse_expr_tree()?;
                    let end_line = expr.end_line;
                    let end_col = expr.end_column;
                    let t = Tree::with_pos(
                        "func_arg_inf",
                        vec![token_node(name.clone()), tree_node(expr)],
                        name.line,
                        name.column,
                        end_line,
                        end_col,
                    );
                    Ok((t, false))
                } else {
                    let th = self.parse_type_hint()?;
                    if self.at_kind("EQUAL") {
                        self.advance();
                        let expr = self.parse_expr_tree()?;
                        let end_line = expr.end_line;
                        let end_col = expr.end_column;
                        let t = Tree::with_pos(
                            "func_arg_typed",
                            vec![token_node(name.clone()), token_node(th), tree_node(expr)],
                            name.line,
                            name.column,
                            end_line,
                            end_col,
                        );
                        Ok((t, false))
                    } else {
                        let end_line = th.end_line;
                        let end_col = th.end_column;
                        let t = Tree::with_pos(
                            "func_arg_typed",
                            vec![token_node(name.clone()), token_node(th)],
                            name.line,
                            name.column,
                            end_line,
                            end_col,
                        );
                        Ok((t, false))
                    }
                }
            } else if self.at_kind("EQUAL") {
                self.advance();
                let expr = self.parse_expr_tree()?;
                let end_line = expr.end_line;
                let end_col = expr.end_column;
                let t = Tree::with_pos(
                    "func_arg_regular",
                    vec![token_node(name.clone()), tree_node(expr)],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                );
                Ok((t, false))
            } else {
                let end_line = name.end_line;
                let end_col = name.end_column;
                let t = Tree::with_pos(
                    "func_arg_regular",
                    vec![token_node(name.clone())],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                );
                Ok((t, false))
            }
        }
    }

    fn parse_if_stmt(&mut self) -> PResult<Tree> {
        let if_tok = self.expect_kind("IF")?;
        let cond = self.parse_expr_tree()?;
        self.expect_kind("COLON")?;
        let body = self.parse_suite(Scope::Function)?;
        let mut branch_children = vec![tree_node(cond)];
        branch_children.extend(body);
        let end_line = branch_children.last().unwrap().end_line();
        let end_col = branch_children.last().unwrap().end_column();
        let first_branch = Tree::with_pos(
            "if_branch",
            branch_children,
            if_tok.line,
            if_tok.column,
            end_line,
            end_col,
        );
        let mut children = vec![tree_node(first_branch)];
        loop {
            let look = self.next_non_nl_pos();
            let look_kind = self
                .tokens
                .get(look)
                .map(|t| t.kind.clone())
                .unwrap_or_default();
            if look_kind == "ELIF" {
                self.pos = look;
                let tok = self.advance();
                let cond = self.parse_expr_tree()?;
                self.expect_kind("COLON")?;
                let body = self.parse_suite(Scope::Function)?;
                let mut bchildren = vec![tree_node(cond)];
                bchildren.extend(body);
                let el = bchildren.last().unwrap().end_line();
                let ec = bchildren.last().unwrap().end_column();
                let branch = Tree::with_pos("elif_branch", bchildren, tok.line, tok.column, el, ec);
                children.push(tree_node(branch));
            } else if look_kind == "ELSE" {
                self.pos = look;
                let tok = self.advance();
                self.expect_kind("COLON")?;
                let body = self.parse_suite(Scope::Function)?;
                let el = body.last().map(|n| n.end_line()).unwrap_or(tok.end_line);
                let ec = body
                    .last()
                    .map(|n| n.end_column())
                    .unwrap_or(tok.end_column);
                let branch = Tree::with_pos("else_branch", body, tok.line, tok.column, el, ec);
                children.push(tree_node(branch));
                break;
            } else {
                break;
            }
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "if_stmt",
            children,
            if_tok.line,
            if_tok.column,
            end_line,
            end_col,
        ))
    }

    fn parse_while_stmt(&mut self) -> PResult<Tree> {
        let tok = self.expect_kind("WHILE")?;
        let cond = self.parse_expr_tree()?;
        self.expect_kind("COLON")?;
        let body = self.parse_suite(Scope::Function)?;
        let mut children = vec![tree_node(cond)];
        children.extend(body);
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "while_stmt",
            children,
            tok.line,
            tok.column,
            end_line,
            end_col,
        ))
    }

    fn parse_for_stmt(&mut self) -> PResult<Tree> {
        let tok = self.expect_kind("FOR")?;
        let name = self.expect_name()?;
        let mut children = vec![token_node(name.clone())];
        let typed = if self.at_kind("COLON") {
            self.advance();
            let th = self.parse_type_hint()?;
            children.push(token_node(th));
            true
        } else {
            false
        };
        self.expect_kind("IN")?;
        let iterable = self.parse_expr_tree()?;
        children.push(tree_node(iterable));
        self.expect_kind("COLON")?;
        let body = self.parse_suite(Scope::Function)?;
        children.extend(body);
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        let rule = if typed { "for_stmt_typed" } else { "for_stmt" };
        Ok(Tree::with_pos(
            rule, children, tok.line, tok.column, end_line, end_col,
        ))
    }

    fn parse_match_stmt(&mut self) -> PResult<Tree> {
        let tok = self.expect_kind("MATCH")?;
        let subject = self.parse_expr_tree()?;
        self.expect_kind("COLON")?;
        self.skip_nl();
        if !self.at_kind("_INDENT") {
            return self.err("Expected indented match body");
        }
        self.advance();
        let mut children = vec![tree_node(subject)];
        let mut branch_count = 0usize;
        loop {
            self.skip_nl();
            if self.at_kind("_DEDENT") {
                break;
            }
            if self.at_eof() {
                return self.err("Unterminated match statement");
            }
            let branch = self.parse_match_branch()?;
            branch_count += 1;
            children.push(tree_node(branch));
        }
        if branch_count == 0 {
            return self.err("Match statement requires at least one branch");
        }
        if !self.at_kind("_DEDENT") {
            return self.err("Expected dedent after match");
        }
        self.advance();
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "match_stmt",
            children,
            tok.line,
            tok.column,
            end_line,
            end_col,
        ))
    }

    fn parse_match_branch(&mut self) -> PResult<Tree> {
        let pattern = self.parse_pattern()?;
        let pattern_start_line = pattern.line;
        let pattern_start_col = pattern.column;
        let mut children = vec![tree_node(pattern)];
        let rule;
        if self.at_kind("WHEN") {
            self.advance();
            let cond = self.parse_expr_tree()?;
            children.push(tree_node(cond));
            self.expect_kind("COLON")?;
            let body = self.parse_suite(Scope::Function)?;
            children.extend(body);
            rule = "guarded_match_branch";
        } else {
            self.expect_kind("COLON")?;
            let body = self.parse_suite(Scope::Function)?;
            children.extend(body);
            rule = "match_branch";
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            rule,
            children,
            pattern_start_line,
            pattern_start_col,
            end_line,
            end_col,
        ))
    }

    fn parse_property_body_def(&mut self) -> PResult<Tree> {
        let indent = self.expect_kind("_INDENT")?;
        let mut children: Vec<Node> = Vec::new();
        // Decide between delegates and custom getters/setters.
        self.skip_nl();
        let token = match self.peek() {
            Some(t) => t.clone(),
            None => return self.err("Empty property body"),
        };
        if !Self::is_get_set_name(&token) {
            return self.err("Expected 'get' or 'set' in property body");
        }
        let next_kind = self.peek_nth(1).map(|t| t.kind.clone()).unwrap_or_default();
        if next_kind == "EQUAL" {
            // delegates
            let first = self.parse_property_delegate()?;
            children.push(tree_node(first));
            let mut saw_comma = false;
            if self.at_kind("COMMA") {
                self.advance();
                saw_comma = true;
                self.skip_nl();
                if self.peek().map(Self::is_get_set_name).unwrap_or(false) {
                    let second = self.parse_property_delegate()?;
                    children.push(tree_node(second));
                } else {
                    return self.err("Expected get/set after ','");
                }
            }
            self.skip_nl();
            if let Some(t) = self.peek() {
                if Self::is_get_set_name(t) && !saw_comma {
                    return self.err("Expected ',' between property delegates");
                }
            }
        } else {
            // custom getters/setters (one or more)
            loop {
                self.skip_nl();
                if self.at_kind("_DEDENT") || self.at_eof() {
                    break;
                }
                let t = match self.peek() {
                    Some(tok) if Self::is_get_set_name(tok) => tok.clone(),
                    _ => return self.err("Expected get/set accessor"),
                };
                if t.value == "set" {
                    let kw = self.expect_name()?;
                    let set_tok = Token {
                        kind: "SET".to_string(),
                        value: kw.value.clone(),
                        ..kw.clone()
                    };
                    self.expect_kind("LPAR")?;
                    let arg = self.expect_name()?;
                    self.expect_kind("RPAR")?;
                    self.expect_kind("COLON")?;
                    let body = self.parse_suite(Scope::Function)?;
                    let mut c = vec![token_node(set_tok.clone()), token_node(arg)];
                    c.extend(body);
                    let el = c.last().unwrap().end_line();
                    let ec = c.last().unwrap().end_column();
                    let tree = Tree::with_pos(
                        "property_custom_setter",
                        c,
                        set_tok.line,
                        set_tok.column,
                        el,
                        ec,
                    );
                    children.push(tree_node(tree));
                } else {
                    let kw = self.expect_name()?;
                    let get_tok = Token {
                        kind: "GET".to_string(),
                        value: kw.value.clone(),
                        ..kw.clone()
                    };
                    let mut c = vec![token_node(get_tok.clone())];
                    if self.at_kind("LPAR") {
                        let open = self.advance();
                        let close = self.expect_kind("RPAR")?;
                        let args = empty_tree_at("property_custom_getter_args", &open, &close);
                        c.push(tree_node(args));
                    }
                    self.expect_kind("COLON")?;
                    let body = self.parse_suite(Scope::Function)?;
                    c.extend(body);
                    let el = c.last().unwrap().end_line();
                    let ec = c.last().unwrap().end_column();
                    let tree = Tree::with_pos(
                        "property_custom_getter",
                        c,
                        get_tok.line,
                        get_tok.column,
                        el,
                        ec,
                    );
                    children.push(tree_node(tree));
                }
            }
        }
        self.skip_nl();
        if !self.at_kind("_DEDENT") {
            return self.err("Expected dedent after property body");
        }
        self.advance();
        if children.is_empty() {
            return self.err("Empty property body");
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "property_body_def",
            children,
            indent.line,
            indent.column,
            end_line,
            end_col,
        ))
    }

    // ---------------------------------------------------------------------
    // Type hints
    // ---------------------------------------------------------------------

    fn parse_type_hint(&mut self) -> PResult<Token> {
        let first = self.expect_name()?;
        let mut start_line = first.line;
        let mut start_col = first.column;
        let mut end_line = first.end_line;
        let mut end_col = first.end_column;
        // dotted type
        while self.at_kind("DOT") {
            if let Some(next) = self.peek_nth(1) {
                if next.kind == "NAME" {
                    self.advance(); // dot
                    let n = self.advance();
                    end_line = n.end_line;
                    end_col = n.end_column;
                    continue;
                }
            }
            break;
        }
        // generic arguments: "[" TYPE ["," TYPE] "]"
        if self.at_kind("LSQB") {
            if let Some(next) = self.peek_nth(1) {
                if next.kind == "NAME" {
                    self.advance(); // [
                    let t1 = self.expect_name()?;
                    // dotted inside type
                    while self.at_kind("DOT") {
                        if let Some(other) = self.peek_nth(1) {
                            if other.kind == "NAME" {
                                self.advance();
                                let _n = self.advance();
                                continue;
                            }
                        }
                        break;
                    }
                    let _ = t1;
                    if self.at_kind("COMMA") {
                        self.advance();
                        let _t2 = self.expect_name()?;
                        while self.at_kind("DOT") {
                            if let Some(other) = self.peek_nth(1) {
                                if other.kind == "NAME" {
                                    self.advance();
                                    let _n = self.advance();
                                    continue;
                                }
                            }
                            break;
                        }
                    }
                    let close = self.expect_kind("RSQB")?;
                    end_line = close.end_line;
                    end_col = close.end_column;
                }
            }
        }
        let mut value = self.slice_pos(start_line, start_col, end_line, end_col);
        if value.is_empty() {
            value = first.value.clone();
        }
        // recompute start from first token (in case value slice issues)
        start_line = first.line;
        start_col = first.column;
        Ok(Token {
            kind: "TYPE_HINT".to_string(),
            value,
            line: start_line,
            column: start_col,
            end_line,
            end_column: end_col,
        })
    }

    // ---------------------------------------------------------------------
    // Expressions
    // ---------------------------------------------------------------------

    fn parse_expr_tree(&mut self) -> PResult<Tree> {
        let start_line;
        let start_col;
        let left = self.parse_expr_prec(0, false)?;
        start_line = node_line(&left);
        start_col = node_col(&left);
        let assignment_op = self.peek().and_then(|t| {
            if matches!(
                t.kind.as_str(),
                "EQUAL"
                    | "PLUSEQ"
                    | "MINUSEQ"
                    | "STAREQ"
                    | "SLASHEQ"
                    | "PERCENTEQ"
                    | "AMPEQ"
                    | "VBAREQ"
                    | "CAREQ"
                    | "LSHIFTEQ"
                    | "RSHIFTEQ"
                    | "POWEQ"
            ) {
                Some(t.clone())
            } else {
                None
            }
        });
        if let Some(op) = assignment_op {
            if !Self::is_attr_expr_like(&left) {
                return self.err("Invalid assignment target");
            }
            self.advance();
            let right = self.parse_expr_prec(0, false)?;
            let end_line = node_end_line(&right);
            let end_col = node_end_col(&right);
            let inner = Tree::with_pos(
                "assnmnt_expr",
                vec![left, token_node(op), right],
                start_line,
                start_col,
                end_line,
                end_col,
            );
            let expr = Tree::with_pos(
                "expr",
                vec![tree_node(inner)],
                start_line,
                start_col,
                end_line,
                end_col,
            );
            Ok(expr)
        } else {
            let end_line = node_end_line(&left);
            let end_col = node_end_col(&left);
            let expr = Tree::with_pos("expr", vec![left], start_line, start_col, end_line, end_col);
            Ok(expr)
        }
    }

    fn is_attr_expr_like(n: &Node) -> bool {
        match n {
            Node::Token(_) => true,
            Node::Tree(t) => matches!(
                t.rule.as_str(),
                "par_expr"
                    | "array"
                    | "dict"
                    | "lambda"
                    | "string"
                    | "rstring"
                    | "get_node"
                    | "node_path"
                    | "string_name"
                    | "unique_node_path"
                    | "getattr"
                    | "subscr_expr"
            ),
        }
    }

    fn parse_expr_prec(&mut self, min_prec: u8, asless: bool) -> PResult<Node> {
        let mut left = self.parse_prefix(asless)?;
        let mut last_was_as = false;
        loop {
            let Some(tok) = self.peek_cloned() else { break };
            // ternary
            if tok.kind == "IF" && PREC_TERNARY >= min_prec {
                let start_line = node_line(&left);
                let start_col = node_col(&left);
                self.advance();
                let true_branch = self.parse_expr_prec(PREC_OR, true)?;
                let else_tok = self.expect_kind("ELSE")?;
                let false_branch = self.parse_expr_prec(PREC_TERNARY, true)?;
                let rule = if asless {
                    "asless_test_expr"
                } else {
                    "test_expr"
                };
                let end_line = node_end_line(&false_branch);
                let end_col = node_end_col(&false_branch);
                left = tree_node(Tree::with_pos(
                    rule,
                    vec![
                        left,
                        token_node(tok),
                        true_branch,
                        token_node(else_tok),
                        false_branch,
                    ],
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                ));
                last_was_as = false;
                continue;
            }
            if tok.kind == "AS" && PREC_AS >= min_prec {
                self.advance();
                let th = self.parse_type_hint()?;
                if last_was_as {
                    if let Node::Tree(ref mut t) = left {
                        if t.rule == "actual_type_cast" {
                            let th_end_line = th.end_line;
                            let th_end_col = th.end_column;
                            t.children.push(token_node(tok));
                            t.children.push(token_node(th));
                            t.end_line = th_end_line;
                            t.end_column = th_end_col;
                            continue;
                        }
                    }
                }
                let start_line = node_line(&left);
                let start_col = node_col(&left);
                let end_line = th.end_line;
                let end_col = th.end_column;
                let cast = Tree::with_pos(
                    "actual_type_cast",
                    vec![left, token_node(tok), token_node(th)],
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                );
                left = tree_node(cast);
                last_was_as = true;
                continue;
            }
            if tok.kind == "IS" && PREC_TYPE_TEST >= min_prec {
                self.advance();
                let op_tok = if self.at_kind("NOT") {
                    let not_tok = self.advance();
                    Token {
                        kind: "IS_NOT".to_string(),
                        value: "is not".to_string(),
                        line: tok.line,
                        column: tok.column,
                        end_line: not_tok.end_line,
                        end_column: not_tok.end_column,
                    }
                } else {
                    tok.clone()
                };
                let th = self.parse_type_hint()?;
                let rule = if asless {
                    "asless_type_test"
                } else {
                    "type_test"
                };
                let end_line = th.end_line;
                let end_col = th.end_column;
                if let Node::Tree(ref mut t) = left {
                    if t.rule == rule {
                        t.children.push(token_node(op_tok));
                        t.children.push(token_node(th));
                        t.end_line = end_line;
                        t.end_column = end_col;
                        last_was_as = false;
                        continue;
                    }
                }
                let start_line = node_line(&left);
                let start_col = node_col(&left);
                left = tree_node(Tree::with_pos(
                    rule,
                    vec![left, token_node(op_tok), token_node(th)],
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                ));
                last_was_as = false;
                continue;
            }
            // content not in
            if tok.kind == "NOT"
                && PREC_CONTENT >= min_prec
                && self.peek_nth(1).map(|t| t.kind == "IN").unwrap_or(false)
            {
                self.advance(); // not
                let in_tok = self.advance(); // in
                let op_tree = Tree::with_pos(
                    "not_in_op",
                    vec![],
                    tok.line,
                    tok.column,
                    in_tok.end_line,
                    in_tok.end_column,
                );
                let rhs = self.parse_expr_prec(PREC_CONTENT + 1, true)?;
                let rule = if asless {
                    "asless_content_test"
                } else {
                    "content_test"
                };
                left = self.combine_binary(left, rule, tree_node(op_tree), rhs, false)?;
                last_was_as = false;
                continue;
            }
            // normal binary operators
            let op_info = match tok.kind.as_str() {
                "OR" | "OROR" if PREC_OR >= min_prec => {
                    Some((PREC_OR, if asless { "asless_or_test" } else { "or_test" }))
                }
                "AND" | "ANDAND" if PREC_AND >= min_prec => Some((
                    PREC_AND,
                    if asless {
                        "asless_and_test"
                    } else {
                        "and_test"
                    },
                )),
                "IN" if PREC_CONTENT >= min_prec => Some((
                    PREC_CONTENT,
                    if asless {
                        "asless_content_test"
                    } else {
                        "content_test"
                    },
                )),
                "EQEQ" | "NEQ" | "LEQ" | "GEQ" | "LESSTHAN" | "MORETHAN"
                    if PREC_COMPARISON >= min_prec =>
                {
                    Some((
                        PREC_COMPARISON,
                        if asless {
                            "asless_comparison"
                        } else {
                            "comparison"
                        },
                    ))
                }
                "VBAR" if PREC_BITW_OR >= min_prec => Some((
                    PREC_BITW_OR,
                    if asless { "asless_bitw_or" } else { "bitw_or" },
                )),
                "CIRCUMFLEX" if PREC_BITW_XOR >= min_prec => Some((
                    PREC_BITW_XOR,
                    if asless {
                        "asless_bitw_xor"
                    } else {
                        "bitw_xor"
                    },
                )),
                "AMPERSAND" if PREC_BITW_AND >= min_prec => Some((
                    PREC_BITW_AND,
                    if asless {
                        "asless_bitw_and"
                    } else {
                        "bitw_and"
                    },
                )),
                "LSHIFT" | "RSHIFT" if PREC_SHIFT >= min_prec => Some((
                    PREC_SHIFT,
                    if asless {
                        "asless_shift_expr"
                    } else {
                        "shift_expr"
                    },
                )),
                "PLUS" | "MINUS" if PREC_ARITH >= min_prec => Some((
                    PREC_ARITH,
                    if asless {
                        "asless_arith_expr"
                    } else {
                        "arith_expr"
                    },
                )),
                "STAR" | "SLASH" | "PERCENT" if PREC_MDR >= min_prec => Some((
                    PREC_MDR,
                    if asless {
                        "asless_mdr_expr"
                    } else {
                        "mdr_expr"
                    },
                )),
                "POW" if PREC_POW >= min_prec => Some((
                    PREC_POW,
                    if asless {
                        "asless_pow_expr"
                    } else {
                        "pow_expr"
                    },
                )),
                _ => None,
            };
            if let Some((prec, rule)) = op_info {
                let is_comparison = rule == "comparison" || rule == "asless_comparison";
                if is_comparison {
                    if let Node::Tree(ref t) = left {
                        if t.rule == "comparison" || t.rule == "asless_comparison" {
                            return self.err("Chained comparison is not allowed");
                        }
                    }
                }
                self.advance();
                let op_node = token_node(tok);
                let rhs = self.parse_expr_prec(prec + 1, true)?;
                left = self.combine_binary(left, rule, op_node, rhs, true)?;
                last_was_as = false;
                continue;
            }
            break;
        }
        Ok(left)
    }

    fn combine_binary(
        &mut self,
        mut left: Node,
        rule: &str,
        op: Node,
        rhs: Node,
        _with_rhs: bool,
    ) -> PResult<Node> {
        if let Node::Tree(ref mut t) = left {
            if t.rule == rule {
                t.children.push(op);
                t.children.push(rhs);
                t.end_line = t.children.last().unwrap().end_line();
                t.end_column = t.children.last().unwrap().end_column();
                return Ok(left);
            }
        }
        let start_line = node_line(&left);
        let start_col = node_col(&left);
        let end_line = node_end_line(&rhs);
        let end_col = node_end_col(&rhs);
        let tree = Tree::with_pos(
            rule,
            vec![left, op, rhs],
            start_line,
            start_col,
            end_line,
            end_col,
        );
        Ok(tree_node(tree))
    }

    // ---------------------------------------------------------------------
    // Prefix / primary / postfix
    // ---------------------------------------------------------------------

    fn parse_prefix(&mut self, asless: bool) -> PResult<Node> {
        let tok = match self.peek_cloned() {
            Some(t) => t,
            None => return self.err("Expected expression"),
        };
        // signed numeric literal (contextual lexer chooses NUMBER/HEX/BIN with sign)
        if tok.kind == "PLUS" || tok.kind == "MINUS" {
            if let Some(next) = self.peek_nth(1).cloned() {
                let contiguous = next.line == tok.line && next.column == tok.end_column;
                if contiguous
                    && matches!(next.kind.as_str(), "NUMBER" | "HEX" | "BIN")
                    && (tok.kind == "MINUS" || next.kind == "NUMBER")
                {
                    self.advance(); // sign
                    self.advance(); // number
                    let value = format!("{}{}", tok.value, next.value);
                    let combined = Token {
                        kind: next.kind.clone(),
                        value,
                        line: tok.line,
                        column: tok.column,
                        end_line: next.end_line,
                        end_column: next.end_column,
                    };
                    return self.parse_postfix_chain(token_node(combined));
                }
            }
        }
        match tok.kind.as_str() {
            "PLUS" => {
                self.advance();
                let atom = self.parse_atom()?;
                self.parse_postfix_chain(atom)
            }
            "MINUS" => {
                self.advance();
                let operand = self.parse_expr_prec(PREC_NEG, true)?;
                let end_line = node_end_line(&operand);
                let end_col = node_end_col(&operand);
                let tree = Tree::with_pos(
                    "asless_actual_neg_expr",
                    vec![token_node(tok.clone()), operand],
                    tok.line,
                    tok.column,
                    end_line,
                    end_col,
                );
                Ok(tree_node(tree))
            }
            "TILDE" => {
                self.advance();
                let operand = self.parse_expr_prec(PREC_BITW_NOT, true)?;
                let end_line = node_end_line(&operand);
                let end_col = node_end_col(&operand);
                let tree = Tree::with_pos(
                    "asless_actual_bitw_not",
                    vec![token_node(tok.clone()), operand],
                    tok.line,
                    tok.column,
                    end_line,
                    end_col,
                );
                Ok(tree_node(tree))
            }
            "NOT" | "BANG" => {
                self.advance();
                let operand = self.parse_expr_prec(PREC_NOT, true)?;
                let end_line = node_end_line(&operand);
                let end_col = node_end_col(&operand);
                let tree = Tree::with_pos(
                    "asless_actual_not_test",
                    vec![token_node(tok.clone()), operand],
                    tok.line,
                    tok.column,
                    end_line,
                    end_col,
                );
                Ok(tree_node(tree))
            }
            "AWAIT" => {
                let mut awaits = Vec::new();
                while self.at_kind("AWAIT") {
                    awaits.push(self.advance());
                }
                let atom = self.parse_atom()?;
                let operand = self.parse_postfix_chain(atom)?;
                let start = awaits.first().unwrap().clone();
                let end_line = node_end_line(&operand);
                let end_col = node_end_col(&operand);
                let mut children: Vec<Node> = awaits.into_iter().map(token_node).collect();
                children.push(operand);
                let tree = Tree::with_pos(
                    "await_expr",
                    children,
                    start.line,
                    start.column,
                    end_line,
                    end_col,
                );
                Ok(tree_node(tree))
            }
            _ => {
                let _ = asless;
                let atom = self.parse_atom()?;
                self.parse_postfix_chain(atom)
            }
        }
    }

    fn parse_postfix_chain(&mut self, mut current: Node) -> PResult<Node> {
        loop {
            if self.at_kind("DOT") {
                let dot = self.advance();
                let mut attr = self.expect_name()?;
                if attr.value == "get" || attr.value == "set" {
                    attr.kind = if attr.value == "set" {
                        "SET".to_string()
                    } else {
                        "GET".to_string()
                    };
                }
                if let Node::Tree(ref mut t) = current {
                    if t.rule == "getattr" {
                        t.children.push(token_node(dot));
                        t.children.push(token_node(attr.clone()));
                        t.end_line = attr.end_line;
                        t.end_column = attr.end_column;
                        continue;
                    }
                }
                let start_line = node_line(&current);
                let start_col = node_col(&current);
                let end_line = attr.end_line;
                let end_col = attr.end_column;
                let tree = Tree::with_pos(
                    "getattr",
                    vec![current, token_node(dot), token_node(attr)],
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                );
                current = tree_node(tree);
                continue;
            }
            if self.at_kind("LSQB") {
                self.advance();
                let index = self.parse_expr_prec(0, false)?;
                let close = self.expect_kind("RSQB")?;
                let start_line = node_line(&current);
                let start_col = node_col(&current);
                let tree = Tree::with_pos(
                    "subscr_expr",
                    vec![current, index],
                    start_line,
                    start_col,
                    close.end_line,
                    close.end_column,
                );
                current = tree_node(tree);
                continue;
            }
            if self.at_kind("LPAR") {
                let (args, close) = self.parse_call_args()?;
                let start_line = node_line(&current);
                let start_col = node_col(&current);
                match current {
                    Node::Token(tok) if tok.kind == "NAME" => {
                        let mut name_tok = tok;
                        if name_tok.value == "get" || name_tok.value == "set" {
                            name_tok.kind = if name_tok.value == "set" {
                                "SET".to_string()
                            } else {
                                "GET".to_string()
                            };
                        }
                        let mut children = vec![token_node(name_tok)];
                        children.extend(args);
                        let tree = Tree::with_pos(
                            "standalone_call",
                            children,
                            start_line,
                            start_col,
                            close.end_line,
                            close.end_column,
                        );
                        current = tree_node(tree);
                        continue;
                    }
                    Node::Tree(ref t) if t.rule == "getattr" => {
                        let mut children = vec![current];
                        children.extend(args);
                        let tree = Tree::with_pos(
                            "getattr_call",
                            children,
                            start_line,
                            start_col,
                            close.end_line,
                            close.end_column,
                        );
                        current = tree_node(tree);
                        continue;
                    }
                    _ => return self.err("Unexpected '('"),
                }
            }
            break;
        }
        Ok(current)
    }

    fn parse_call_args(&mut self) -> PResult<(Vec<Node>, Token)> {
        let open = self.expect_kind("LPAR")?;
        let mut children = Vec::new();
        if self.at_kind("RPAR") {
            let close = self.advance();
            return Ok((children, close));
        }
        loop {
            let arg = self.parse_expr_prec(0, false)?;
            children.push(arg);
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RPAR") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RPAR")?;
        let _ = open;
        Ok((children, close))
    }

    fn parse_atom(&mut self) -> PResult<Node> {
        let tok = match self.peek_cloned() {
            Some(t) => t,
            None => return self.err("Expected expression"),
        };
        match tok.kind.as_str() {
            "LPAR" => {
                let open = self.advance();
                let inner = self.parse_expr_prec(0, false)?;
                let close = self.expect_kind("RPAR")?;
                Ok(tree_node(Tree::with_pos(
                    "par_expr",
                    vec![inner],
                    open.line,
                    open.column,
                    close.end_line,
                    close.end_column,
                )))
            }
            "LSQB" => self.parse_array(),
            "LBRACE" => self.parse_dict(),
            "NAME" => {
                let t = self.advance();
                Ok(token_node(t))
            }
            "HEX" | "BIN" | "NUMBER" => {
                let t = self.advance();
                Ok(token_node(t))
            }
            "REGULAR_STRING" | "LONG_STRING" | "REGULAR_RSTRING" | "LONG_RSTRING" => {
                let t = self.advance();
                Ok(self.make_string_node(t))
            }
            "DOLLAR" => self.parse_get_node(),
            "CIRCUMFLEX" => {
                let caret = self.advance();
                let st = self
                    .expect_kind("REGULAR_STRING")
                    .or_else(|_| self.expect_kind_after("LONG_STRING"))?;
                let sn = self.make_string_node(st.clone());
                let tree = Tree::with_pos(
                    "node_path",
                    vec![sn],
                    caret.line,
                    caret.column,
                    st.end_line,
                    st.end_column,
                );
                Ok(tree_node(tree))
            }
            "AMPERSAND" => {
                let amp = self.advance();
                let st = self
                    .expect_kind("REGULAR_STRING")
                    .or_else(|_| self.expect_kind_after("LONG_STRING"))?;
                let sn = self.make_string_node(st.clone());
                let tree = Tree::with_pos(
                    "string_name",
                    vec![sn],
                    amp.line,
                    amp.column,
                    st.end_line,
                    st.end_column,
                );
                Ok(tree_node(tree))
            }
            "PERCENT" => {
                let tree = self.parse_unique_node_path()?;
                Ok(tree_node(tree))
            }
            "FUNC" => {
                let tree = self.parse_lambda()?;
                Ok(tree_node(tree))
            }
            _ if Self::is_keyword_kind(&tok.kind) => {
                let mut t = self.advance();
                t.kind = "NAME".to_string();
                Ok(token_node(t))
            }
            _ => self.err(format!("Unexpected token '{}'", tok.value)),
        }
    }

    fn expect_kind_after(&mut self, kind: &str) -> PResult<Token> {
        if self.at_kind(kind) {
            Ok(self.advance())
        } else {
            self.err(format!("Expected {}", kind))
        }
    }

    fn parse_array(&mut self) -> PResult<Node> {
        let open = self.expect_kind("LSQB")?;
        let mut children = Vec::new();
        if self.at_kind("RSQB") {
            let close = self.advance();
            return Ok(tree_node(empty_tree_at("array", &open, &close)));
        }
        loop {
            let elem = self.parse_expr_prec(0, false)?;
            children.push(elem);
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RSQB") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RSQB")?;
        Ok(tree_node(Tree::with_pos(
            "array",
            children,
            open.line,
            open.column,
            close.end_line,
            close.end_column,
        )))
    }

    fn parse_dict(&mut self) -> PResult<Node> {
        let open = self.expect_kind("LBRACE")?;
        if self.at_kind("RBRACE") {
            let close = self.advance();
            return Ok(tree_node(empty_tree_at("dict", &open, &close)));
        }
        let is_eq =
            self.at_kind("NAME") && self.peek_nth(1).map(|t| t.kind == "EQUAL").unwrap_or(false);
        let mut children = Vec::new();
        loop {
            if is_eq {
                let name = self.expect_name()?;
                self.expect_kind("EQUAL")?;
                let value = self.parse_expr_prec(0, false)?;
                let end_line = node_end_line(&value);
                let end_col = node_end_col(&value);
                children.push(tree_node(Tree::with_pos(
                    "eq_dict_element",
                    vec![token_node(name.clone()), value],
                    name.line,
                    name.column,
                    end_line,
                    end_col,
                )));
            } else {
                let key = self.parse_expr_prec(0, false)?;
                self.expect_kind("COLON")?;
                let value = self.parse_expr_prec(0, false)?;
                let start_line = node_line(&key);
                let start_col = node_col(&key);
                let end_line = node_end_line(&value);
                let end_col = node_end_col(&value);
                children.push(tree_node(Tree::with_pos(
                    "c_dict_element",
                    vec![key, value],
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                )));
            }
            if self.at_kind("COMMA") {
                let comma = self.advance();
                if self.at_kind("RBRACE") {
                    children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                    break;
                }
                continue;
            } else {
                break;
            }
        }
        let close = self.expect_kind("RBRACE")?;
        Ok(tree_node(Tree::with_pos(
            "dict",
            children,
            open.line,
            open.column,
            close.end_line,
            close.end_column,
        )))
    }

    fn parse_path(&mut self) -> PResult<Tree> {
        let mut children = Vec::new();
        let (start_line, start_col);
        if self.at_kind("SLASH") {
            let slash = self.advance();
            start_line = slash.line;
            start_col = slash.column;
            children.push(token_node(slash));
        } else {
            let first = self.expect_name()?;
            start_line = first.line;
            start_col = first.column;
            children.push(token_node(first));
        }
        // If we consumed leading slash, need a NAME right after.
        if start_line != 0
            && children.len() == 1
            && children[0]
                .token_ref()
                .map(|t| t.kind == "SLASH")
                .unwrap_or(false)
        {
            let n = self.expect_name()?;
            children.push(token_node(n));
        }
        while self.at_kind("SLASH") {
            if self
                .peek_nth(1)
                .map(|t| t.kind == "NAME" || t.kind == "PERCENT")
                .unwrap_or(false)
            {
                let slash = self.advance();
                children.push(token_node(slash));
                if self.at_kind("PERCENT") {
                    let pct = self.advance();
                    children.push(token_node(pct));
                }
                let n = self.expect_name()?;
                children.push(token_node(n));
            } else {
                break;
            }
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "path", children, start_line, start_col, end_line, end_col,
        ))
    }

    fn parse_unique_node_path(&mut self) -> PResult<Tree> {
        let pct = self.expect_kind("PERCENT")?;
        let mut children = vec![token_node(pct.clone())];
        let end_line;
        let end_col;
        if let Some(t) = self.peek().cloned() {
            if t.kind == "REGULAR_STRING" {
                self.advance();
                end_line = t.end_line;
                end_col = t.end_column;
                children.push(token_node(t));
            } else if t.kind == "NAME" || t.kind == "SLASH" {
                let path = self.parse_path()?;
                end_line = path.end_line;
                end_col = path.end_column;
                children.push(tree_node(path));
            } else {
                return self.err("Expected node path after '%'");
            }
        } else {
            return self.err("Expected node path after '%'");
        }
        Ok(Tree::with_pos(
            "unique_node_path",
            children,
            pct.line,
            pct.column,
            end_line,
            end_col,
        ))
    }

    fn parse_get_node(&mut self) -> PResult<Node> {
        let dollar = self.expect_kind("DOLLAR")?;
        let mut children = Vec::new();
        let end_line;
        let end_col;
        if let Some(t) = self.peek().cloned() {
            if Self::is_plain_string_token(&t) {
                self.advance();
                let s = self.make_string_node(t.clone());
                end_line = t.end_line;
                end_col = t.end_column;
                children.push(s);
            } else if t.kind == "PERCENT" {
                let u = self.parse_unique_node_path()?;
                end_line = u.end_line;
                end_col = u.end_column;
                children.push(tree_node(u));
            } else if t.kind == "NAME" || t.kind == "SLASH" {
                let p = self.parse_path()?;
                end_line = p.end_line;
                end_col = p.end_column;
                children.push(tree_node(p));
            } else {
                return self.err("Expected node path after '$'");
            }
        } else {
            return self.err("Expected node path after '$'");
        }
        Ok(tree_node(Tree::with_pos(
            "get_node",
            children,
            dollar.line,
            dollar.column,
            end_line,
            end_col,
        )))
    }

    fn parse_lambda(&mut self) -> PResult<Tree> {
        let func = self.expect_kind("FUNC")?;
        let mut header_children = Vec::new();
        if self.at_kind("NAME") {
            let name = self.advance();
            header_children.push(token_node(name));
        }
        let args = self.parse_func_args()?;
        header_children.push(tree_node(args));
        if self.at_kind("ARROW") {
            self.advance();
            let th = self.parse_type_hint()?;
            header_children.push(token_node(th));
        }
        let colon = self.expect_kind("COLON")?;
        let header = Tree::with_pos(
            "lambda_header",
            header_children,
            func.line,
            func.column,
            colon.end_line,
            colon.end_column,
        );
        let mut children = vec![tree_node(header)];
        if self.at_kind("_NL") {
            self.skip_nl();
            if !self.at_kind("_INDENT") {
                return self.err("Expected indented lambda body");
            }
            self.advance();
            let body = self.parse_block(Scope::Function, true)?;
            if body.is_empty() {
                return self.err("Empty lambda body");
            }
            if !self.at_kind("_DEDENT") {
                return self.err("Expected dedent after lambda body");
            }
            self.advance();
            children.extend(body);
        } else {
            let body = self.parse_lambda_standalone_suite()?;
            children.extend(body);
        }
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(Tree::with_pos(
            "lambda",
            children,
            func.line,
            func.column,
            end_line,
            end_col,
        ))
    }

    fn parse_lambda_standalone_suite(&mut self) -> PResult<Vec<Node>> {
        let mut out = Vec::new();
        while self.at_kind("AT") {
            out.push(tree_node(self.parse_annotation()?));
        }
        if self.at_kind("IF")
            || self.at_kind("WHILE")
            || self.at_kind("FOR")
            || self.at_kind("MATCH")
        {
            let node = self.parse_compound_stmt(Scope::Function)?;
            out.push(tree_node(node));
            return Ok(out);
        }
        if self.at_kind("_NL")
            || self.at_kind("_DEDENT")
            || self.at_eof()
            || self.at_kind("COMMA")
            || self.at_kind("RPAR")
            || self.at_kind("RSQB")
            || self.at_kind("RBRACE")
        {
            if out.is_empty() {
                return self.err("Expected lambda body");
            }
            return Ok(out);
        }
        loop {
            let stmt = self.parse_simple_func_stmt()?;
            out.push(tree_node(stmt));
            if self.at_kind("SEMICOLON") {
                self.advance();
                if self.at_kind("_NL")
                    || self.at_kind("_DEDENT")
                    || self.at_eof()
                    || self.at_kind("COMMA")
                    || self.at_kind("RPAR")
                    || self.at_kind("RSQB")
                    || self.at_kind("RBRACE")
                {
                    break;
                }
                while self.at_kind("AT") {
                    out.push(tree_node(self.parse_annotation()?));
                }
                continue;
            } else {
                break;
            }
        }
        if !(self.at_kind("_NL")
            || self.at_kind("_DEDENT")
            || self.at_eof()
            || self.at_kind("COMMA")
            || self.at_kind("RPAR")
            || self.at_kind("RSQB")
            || self.at_kind("RBRACE"))
        {
            return self.err("Unexpected token after lambda body");
        }
        Ok(out)
    }

    // ---------------------------------------------------------------------
    // Pattern matching
    // ---------------------------------------------------------------------

    fn parse_pattern(&mut self) -> PResult<Tree> {
        let first = self.parse_pattern_expr(0)?;
        let start_line = node_line(&first);
        let start_col = node_col(&first);
        let mut items = vec![first];
        while self.at_kind("COMMA") {
            self.advance();
            let next = self.parse_pattern_expr(0)?;
            items.push(next);
        }
        let (children, end_line, end_col) = if items.len() == 1 {
            let n = items.pop().unwrap();
            let el = node_end_line(&n);
            let ec = node_end_col(&n);
            (vec![n], el, ec)
        } else {
            let el = node_end_line(items.last().unwrap());
            let ec = node_end_col(items.last().unwrap());
            let list = Tree::with_pos("list_pattern", items, start_line, start_col, el, ec);
            (vec![tree_node(list)], el, ec)
        };
        Ok(Tree::with_pos(
            "pattern", children, start_line, start_col, end_line, end_col,
        ))
    }

    fn parse_pattern_expr(&mut self, min_prec: u8) -> PResult<Node> {
        let mut left = self.parse_pattern_prefix()?;
        loop {
            let Some(tok) = self.peek_cloned() else { break };
            if tok.kind == "IF" && PP_TERNARY >= min_prec {
                let start_line = node_line(&left);
                let start_col = node_col(&left);
                self.advance();
                let true_branch = self.parse_pattern_expr(PP_OR)?;
                let else_tok = self.expect_kind("ELSE")?;
                let false_branch = self.parse_pattern_expr(PP_TERNARY)?;
                let end_line = node_end_line(&false_branch);
                let end_col = node_end_col(&false_branch);
                left = tree_node(Tree::with_pos(
                    "test_pattern",
                    vec![
                        left,
                        token_node(tok),
                        true_branch,
                        token_node(else_tok),
                        false_branch,
                    ],
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                ));
                continue;
            }
            let (prec, rule) = match tok.kind.as_str() {
                "OR" | "OROR" if PP_OR >= min_prec => (PP_OR, "or_pattern"),
                "AND" | "ANDAND" if PP_AND >= min_prec => (PP_AND, "and_pattern"),
                "EQEQ" | "NEQ" | "LEQ" | "GEQ" | "LESSTHAN" | "MORETHAN" if PP_COMP >= min_prec => {
                    (PP_COMP, "comp_pattern")
                }
                "VBAR" if PP_BITW_OR >= min_prec => (PP_BITW_OR, "bitw_or_pattern"),
                "CIRCUMFLEX" if PP_BITW_XOR >= min_prec => (PP_BITW_XOR, "bitw_xor_pattern"),
                "AMPERSAND" if PP_BITW_AND >= min_prec => (PP_BITW_AND, "bitw_and_pattern"),
                "LSHIFT" | "RSHIFT" if PP_SHIFT >= min_prec => (PP_SHIFT, "shift_pattern"),
                "PLUS" | "MINUS" if PP_ARITH >= min_prec => (PP_ARITH, "arith_pattern"),
                "STAR" | "SLASH" | "PERCENT" if PP_MDR >= min_prec => (PP_MDR, "mdr_pattern"),
                _ => break,
            };
            if rule == "comp_pattern" {
                if let Node::Tree(ref t) = left {
                    if t.rule == "comp_pattern" {
                        return self.err("Chained comparison is not allowed");
                    }
                }
            }
            self.advance();
            let rhs = self.parse_pattern_expr(prec + 1)?;
            if let Node::Tree(ref mut t) = left {
                if t.rule == rule {
                    t.children.push(token_node(tok));
                    t.children.push(rhs);
                    t.end_line = t.children.last().unwrap().end_line();
                    t.end_column = t.children.last().unwrap().end_column();
                    continue;
                }
            }
            let start_line = node_line(&left);
            let start_col = node_col(&left);
            let end_line = node_end_line(&rhs);
            let end_col = node_end_col(&rhs);
            left = tree_node(Tree::with_pos(
                rule,
                vec![left, token_node(tok), rhs],
                start_line,
                start_col,
                end_line,
                end_col,
            ));
        }
        Ok(left)
    }

    fn parse_pattern_prefix(&mut self) -> PResult<Node> {
        let tok = match self.peek_cloned() {
            Some(t) => t,
            None => return self.err("Expected pattern"),
        };
        if tok.kind == "PLUS" {
            if let Some(next) = self.peek_nth(1).cloned() {
                let contiguous = next.line == tok.line && next.column == tok.end_column;
                if contiguous && next.kind == "NUMBER" {
                    self.advance();
                    self.advance();
                    let combined = Token {
                        kind: next.kind.clone(),
                        value: format!("{}{}", tok.value, next.value),
                        line: tok.line,
                        column: tok.column,
                        end_line: next.end_line,
                        end_column: next.end_column,
                    };
                    return self.parse_pattern_atom_with_attr(token_node(combined));
                }
            }
        }
        if tok.kind == "MINUS" {
            if let Some(next) = self.peek_nth(1).cloned() {
                let contiguous = next.line == tok.line && next.column == tok.end_column;
                if contiguous && matches!(next.kind.as_str(), "NUMBER" | "HEX" | "BIN") {
                    self.advance();
                    self.advance();
                    let combined = Token {
                        kind: next.kind.clone(),
                        value: format!("{}{}", tok.value, next.value),
                        line: tok.line,
                        column: tok.column,
                        end_line: next.end_line,
                        end_column: next.end_column,
                    };
                    return self.parse_pattern_atom_with_attr(token_node(combined));
                }
            }
            self.advance();
            let operand = self.parse_pattern_expr(PP_NEG)?;
            let end_line = node_end_line(&operand);
            let end_col = node_end_col(&operand);
            return Ok(tree_node(Tree::with_pos(
                "neg_pattern",
                vec![token_node(tok.clone()), operand],
                tok.line,
                tok.column,
                end_line,
                end_col,
            )));
        }
        if tok.kind == "TILDE" {
            self.advance();
            let operand = self.parse_pattern_expr(PP_TILDE)?;
            let end_line = node_end_line(&operand);
            let end_col = node_end_col(&operand);
            return Ok(tree_node(Tree::with_pos(
                "bitw_not_pattern",
                vec![token_node(tok.clone()), operand],
                tok.line,
                tok.column,
                end_line,
                end_col,
            )));
        }
        if tok.kind == "NOT" || tok.kind == "BANG" {
            self.advance();
            let operand = self.parse_pattern_expr(PP_NOT)?;
            let end_line = node_end_line(&operand);
            let end_col = node_end_col(&operand);
            return Ok(tree_node(Tree::with_pos(
                "not_pattern",
                vec![token_node(tok.clone()), operand],
                tok.line,
                tok.column,
                end_line,
                end_col,
            )));
        }
        let atom = self.parse_pattern_call_atom()?;
        self.parse_pattern_atom_with_attr(atom)
    }

    fn parse_pattern_atom_with_attr(&mut self, base: Node) -> PResult<Node> {
        let mut children = vec![base];
        while self.at_kind("DOT") {
            let dot = self.advance();
            let next = self.parse_pattern_call_atom()?;
            children.push(token_node(dot));
            children.push(next);
        }
        if children.len() == 1 {
            return Ok(children.pop().unwrap());
        }
        let start_line = children[0].line();
        let start_col = children[0].column();
        let end_line = children.last().unwrap().end_line();
        let end_col = children.last().unwrap().end_column();
        Ok(tree_node(Tree::with_pos(
            "attr_pattern",
            children,
            start_line,
            start_col,
            end_line,
            end_col,
        )))
    }

    fn parse_pattern_call_atom(&mut self) -> PResult<Node> {
        let tok = match self.peek_cloned() {
            Some(t) => t,
            None => return self.err("Expected pattern"),
        };
        match tok.kind.as_str() {
            "NAME" if tok.value == "_" => {
                self.advance();
                Ok(tree_node(empty_tree_tok("wildcard_pattern", &tok)))
            }
            "NAME" => {
                if self.at_kind("NAME")
                    && self.peek_nth(1).map(|t| t.kind == "LPAR").unwrap_or(false)
                {
                    let name = self.advance();
                    self.advance(); // (
                    let mut items = Vec::new();
                    loop {
                        let item = self.parse_pattern_expr(0)?;
                        items.push(item);
                        if self.at_kind("COMMA") {
                            self.advance();
                            continue;
                        } else {
                            break;
                        }
                    }
                    let close = self.expect_kind("RPAR")?;
                    let list_node = if items.len() == 1 {
                        items.pop().unwrap()
                    } else {
                        let st = items[0].line();
                        let sc = items[0].column();
                        let el = items.last().unwrap().end_line();
                        let ec = items.last().unwrap().end_column();
                        tree_node(Tree::with_pos("list_pattern", items, st, sc, el, ec))
                    };
                    let end_line = close.end_line;
                    let end_col = close.end_column;
                    let tree = Tree::with_pos(
                        "call_pattern",
                        vec![token_node(name.clone()), list_node],
                        name.line,
                        name.column,
                        end_line,
                        end_col,
                    );
                    Ok(tree_node(tree))
                } else {
                    let t = self.advance();
                    Ok(token_node(t))
                }
            }
            "VAR" => {
                let var = self.advance();
                let name = self.expect_name()?;
                let end_line = name.end_line;
                let end_col = name.end_column;
                Ok(tree_node(Tree::with_pos(
                    "var_capture_pattern",
                    vec![token_node(name)],
                    var.line,
                    var.column,
                    end_line,
                    end_col,
                )))
            }
            "DOTDOT" => {
                let t = self.advance();
                Ok(tree_node(empty_tree_tok("etc_pattern", &t)))
            }
            "LPAR" => {
                let open = self.advance();
                let inner = self.parse_pattern_expr(0)?;
                let close = self.expect_kind("RPAR")?;
                Ok(tree_node(Tree::with_pos(
                    "par_pattern",
                    vec![inner],
                    open.line,
                    open.column,
                    close.end_line,
                    close.end_column,
                )))
            }
            "LSQB" => {
                let open = self.expect_kind("LSQB")?;
                let mut children = Vec::new();
                if self.at_kind("RSQB") {
                    let close = self.advance();
                    return Ok(tree_node(empty_tree_at("array_pattern", &open, &close)));
                }
                loop {
                    let item = self.parse_pattern_expr(0)?;
                    children.push(item);
                    if self.at_kind("COMMA") {
                        let comma = self.advance();
                        if self.at_kind("RSQB") {
                            children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                            break;
                        }
                        continue;
                    } else {
                        break;
                    }
                }
                let close = self.expect_kind("RSQB")?;
                Ok(tree_node(Tree::with_pos(
                    "array_pattern",
                    children,
                    open.line,
                    open.column,
                    close.end_line,
                    close.end_column,
                )))
            }
            "LBRACE" => {
                let open = self.expect_kind("LBRACE")?;
                let mut children = Vec::new();
                if self.at_kind("RBRACE") {
                    let close = self.advance();
                    return Ok(tree_node(empty_tree_at("dict_pattern", &open, &close)));
                }
                loop {
                    let first = self.parse_pattern_expr(0)?;
                    if self.at_kind("COLON") {
                        self.advance();
                        let value = self.parse_pattern_expr(0)?;
                        let st = node_line(&first);
                        let sc = node_col(&first);
                        let el = node_end_line(&value);
                        let ec = node_end_col(&value);
                        children.push(tree_node(Tree::with_pos(
                            "kv_pair_pattern",
                            vec![first, value],
                            st,
                            sc,
                            el,
                            ec,
                        )));
                    } else {
                        children.push(first);
                    }
                    if self.at_kind("COMMA") {
                        let comma = self.advance();
                        if self.at_kind("RBRACE") {
                            children.push(tree_node(empty_tree_tok("trailing_comma", &comma)));
                            break;
                        }
                        continue;
                    } else {
                        break;
                    }
                }
                let close = self.expect_kind("RBRACE")?;
                Ok(tree_node(Tree::with_pos(
                    "dict_pattern",
                    children,
                    open.line,
                    open.column,
                    close.end_line,
                    close.end_column,
                )))
            }
            "NUMBER" | "HEX" | "BIN" => {
                let t = self.advance();
                Ok(token_node(t))
            }
            "REGULAR_STRING" | "LONG_STRING" | "REGULAR_RSTRING" | "LONG_RSTRING" => {
                let t = self.advance();
                Ok(self.make_string_node(t))
            }
            "DOLLAR" => self.parse_get_node(),
            "CIRCUMFLEX" => {
                let caret = self.advance();
                let st = self
                    .expect_kind("REGULAR_STRING")
                    .or_else(|_| self.expect_kind_after("LONG_STRING"))?;
                let sn = self.make_string_node(st.clone());
                let tree = Tree::with_pos(
                    "node_path",
                    vec![sn],
                    caret.line,
                    caret.column,
                    st.end_line,
                    st.end_column,
                );
                Ok(tree_node(tree))
            }
            "AMPERSAND" => {
                let amp = self.advance();
                let st = self
                    .expect_kind("REGULAR_STRING")
                    .or_else(|_| self.expect_kind_after("LONG_STRING"))?;
                let sn = self.make_string_node(st.clone());
                let tree = Tree::with_pos(
                    "string_name",
                    vec![sn],
                    amp.line,
                    amp.column,
                    st.end_line,
                    st.end_column,
                );
                Ok(tree_node(tree))
            }
            "PERCENT" => {
                let tree = self.parse_unique_node_path()?;
                Ok(tree_node(tree))
            }
            _ if Self::is_keyword_kind(&tok.kind) => {
                let mut t = self.advance();
                t.kind = "NAME".to_string();
                Ok(token_node(t))
            }
            _ => self.err(format!("Unexpected token in pattern '{}'", tok.value)),
        }
    }
}
