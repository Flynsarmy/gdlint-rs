//! GDScript lexer and indentation post-processor.
//!
//! Mirrors gdtoolkit's Lark grammar terminals plus `GDScriptIndenter` closely
//! enough that the parser in `parser.rs` can reproduce Lark's parse trees.

use crate::ast::Token;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct LexError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl LexError {
    fn new(message: impl Into<String>, line: usize, column: usize) -> Self {
        Self {
            message: message.into(),
            line,
            column,
        }
    }
}

struct Cursor<'a> {
    src: &'a str,
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> Cursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek_char(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_nth(&self, n: usize) -> Option<char> {
        self.rest().chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek_char()?;
        self.pos += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn bump_n(&mut self, n: usize) {
        for _ in 0..n {
            if self.bump().is_none() {
                break;
            }
        }
    }
}

fn is_name_start(c: char) -> bool {
    if c == '_' {
        return true;
    }
    if unicode_ident::is_xid_start(c) {
        return true;
    }
    let u = c as u32;
    (0x037a..=0x037d).contains(&u)
        || (0x309b..=0x309f).contains(&u)
        || (0xfe70..=0xfe74).contains(&u)
        || (0xfe76..=0xfefc).contains(&u)
}

fn is_name_continue(c: char) -> bool {
    if c == '_' {
        return true;
    }
    if unicode_ident::is_xid_continue(c) {
        return true;
    }
    let u = c as u32;
    (0x037a..=0x037d).contains(&u)
        || (0xfe76..=0xfefc).contains(&u)
        || (0x309b..=0x309f).contains(&u)
        || (0xfe70..=0xfe74).contains(&u)
}

fn keyword_kind(word: &str) -> Option<&'static str> {
    Some(match word {
        "pass" => "PASS",
        "enum" => "ENUM",
        "signal" => "SIGNAL",
        "extends" => "EXTENDS",
        "class_name" => "CLASS_NAME",
        "class" => "CLASS",
        "static" => "STATIC",
        "var" => "VAR",
        "const" => "CONST",
        "func" => "FUNC",
        "break" => "BREAK",
        "breakpoint" => "BREAKPOINT",
        "continue" => "CONTINUE",
        "return" => "RETURN",
        "if" => "IF",
        "elif" => "ELIF",
        "else" => "ELSE",
        "while" => "WHILE",
        "for" => "FOR",
        "in" => "IN",
        "match" => "MATCH",
        "when" => "WHEN",
        "not" => "NOT",
        "and" => "AND",
        "or" => "OR",
        "as" => "AS",
        "is" => "IS",
        "await" => "AWAIT",
        _ => return None,
    })
}

fn mk_token(kind: &str, value: String, sl: usize, sc: usize, el: usize, ec: usize) -> Token {
    Token {
        kind: kind.to_string(),
        value,
        line: sl,
        column: sc,
        end_line: el,
        end_column: ec,
    }
}

fn scan_nl(c: &mut Cursor) -> Token {
    let sl = c.line;
    let sc = c.col;
    let start = c.pos;
    loop {
        match c.peek_char() {
            Some('#') => {
                while let Some(ch) = c.peek_char() {
                    if ch == '\n' || ch == '\r' {
                        break;
                    }
                    c.bump();
                }
            }
            Some('\n') => {
                c.bump();
                while let Some(ch) = c.peek_char() {
                    if ch == ' ' || ch == '\t' {
                        c.bump();
                    } else {
                        break;
                    }
                }
            }
            Some('\r') if c.peek_nth(1) == Some('\n') => {
                c.bump();
                c.bump();
                while let Some(ch) = c.peek_char() {
                    if ch == ' ' || ch == '\t' {
                        c.bump();
                    } else {
                        break;
                    }
                }
            }
            _ => break,
        }
    }
    mk_token(
        "_NL",
        c.src[start..c.pos].to_string(),
        sl,
        sc,
        c.line,
        c.col,
    )
}

fn scan_long_string(c: &mut Cursor, raw: bool, quote: char) -> Result<Token, LexError> {
    let sl = c.line;
    let sc = c.col;
    let start = c.pos;
    // consume opening triple (caller starts at the opening quote; raw prefix handled by caller)
    c.bump_n(3);
    let mut backslashes = 0usize;
    loop {
        match c.peek_char() {
            None => {
                return Err(LexError::new("Unterminated string", sl, sc));
            }
            Some(ch) => {
                if ch == quote && c.peek_nth(1) == Some(quote) && c.peek_nth(2) == Some(quote) {
                    if backslashes % 2 == 0 {
                        c.bump_n(3);
                        let kind = if raw { "LONG_RSTRING" } else { "LONG_STRING" };
                        return Ok(mk_token(
                            kind,
                            c.src[start..c.pos].to_string(),
                            sl,
                            sc,
                            c.line,
                            c.col,
                        ));
                    }
                }
                if ch == '\\' {
                    backslashes += 1;
                } else {
                    backslashes = 0;
                }
                c.bump();
            }
        }
    }
}

fn scan_regular_string(c: &mut Cursor, raw: bool, quote: char) -> Result<Token, LexError> {
    let sl = c.line;
    let sc = c.col;
    let start = c.pos;
    c.bump(); // opening quote
    let mut backslashes = 0usize;
    loop {
        match c.peek_char() {
            None | Some('\n') | Some('\r') => {
                return Err(LexError::new("Unterminated string", sl, sc));
            }
            Some(ch) => {
                if ch == quote && backslashes % 2 == 0 {
                    c.bump();
                    let kind = if raw {
                        "REGULAR_RSTRING"
                    } else {
                        "REGULAR_STRING"
                    };
                    return Ok(mk_token(
                        kind,
                        c.src[start..c.pos].to_string(),
                        sl,
                        sc,
                        c.line,
                        c.col,
                    ));
                }
                if ch == '\\' {
                    backslashes += 1;
                } else {
                    backslashes = 0;
                }
                c.bump();
            }
        }
    }
}

fn scan_number(c: &mut Cursor) -> Token {
    let sl = c.line;
    let sc = c.col;
    let start = c.pos;
    // hex/bin
    if c.peek_char() == Some('0') {
        match c.peek_nth(1) {
            Some('x') => {
                let after = c.peek_nth(2);
                if after.map(|ch| ch.is_ascii_hexdigit()).unwrap_or(false) {
                    c.bump_n(2);
                    while let Some(ch) = c.peek_char() {
                        if ch.is_ascii_hexdigit() || ch == '_' {
                            c.bump();
                        } else {
                            break;
                        }
                    }
                    return mk_token(
                        "HEX",
                        c.src[start..c.pos].to_string(),
                        sl,
                        sc,
                        c.line,
                        c.col,
                    );
                }
            }
            Some('b') => {
                let after = c.peek_nth(2);
                if after == Some('0') || after == Some('1') {
                    c.bump_n(2);
                    while let Some(ch) = c.peek_char() {
                        if ch == '0' || ch == '1' || ch == '_' {
                            c.bump();
                        } else {
                            break;
                        }
                    }
                    return mk_token(
                        "BIN",
                        c.src[start..c.pos].to_string(),
                        sl,
                        sc,
                        c.line,
                        c.col,
                    );
                }
            }
            _ => {}
        }
    }
    // number
    let mut has_digits = false;
    while let Some(ch) = c.peek_char() {
        if ch.is_ascii_digit() || ch == '_' {
            has_digits = true;
            c.bump();
        } else {
            break;
        }
    }
    if c.peek_char() == Some('.') {
        // decimal point; don't eat `..`
        if c.peek_nth(1) == Some('.') {
            // leave
        } else {
            c.bump();
            while let Some(ch) = c.peek_char() {
                if ch.is_ascii_digit() || ch == '_' {
                    c.bump();
                } else {
                    break;
                }
            }
        }
    } else if !has_digits && c.peek_char() == Some('.') {
        // unreachable (handled before call)
    }
    // exponent
    if matches!(c.peek_char(), Some('e') | Some('E')) {
        let mut k = 1usize;
        if matches!(c.peek_nth(k), Some('+') | Some('-')) {
            k += 1;
        }
        if c.peek_nth(k).map(|ch| ch.is_ascii_digit()).unwrap_or(false) {
            c.bump_n(k);
            while let Some(ch) = c.peek_char() {
                if ch.is_ascii_digit() || ch == '_' {
                    c.bump();
                } else {
                    break;
                }
            }
        }
    }
    mk_token(
        "NUMBER",
        c.src[start..c.pos].to_string(),
        sl,
        sc,
        c.line,
        c.col,
    )
}

/// Raw tokenization, matching Lark's terminals (including `_NL` tokens which carry
/// newline/comment/indentation runs).
fn raw_lex(src: &str) -> Result<Vec<Token>, LexError> {
    let mut c = Cursor::new(src);
    let mut out = Vec::new();
    loop {
        // skip WS_INLINE and LINE_CONT
        loop {
            let mut progressed = false;
            while let Some(ch) = c.peek_char() {
                if ch == ' ' || ch == '\t' || ch == '\u{0c}' {
                    c.bump();
                    progressed = true;
                } else {
                    break;
                }
            }
            if c.peek_char() == Some('\\') {
                // LINE_CONT: \\[\t \f]*\r?\n
                let rest = c.rest();
                let mut iter = rest.char_indices();
                let mut ok = false;
                let mut eat_bytes = 0usize;
                if let Some((_, '\\')) = iter.next() {
                    for (idx, ch) in rest[1..].char_indices() {
                        let idx_after = 1 + idx;
                        if ch == '\t' || ch == ' ' || ch == '\u{0c}' {
                            continue;
                        }
                        if ch == '\n' {
                            eat_bytes = idx_after + ch.len_utf8();
                            ok = true;
                        } else if ch == '\r' && rest[idx_after + 1..].starts_with('\n') {
                            eat_bytes = idx_after + 2;
                            ok = true;
                        }
                        break;
                    }
                }
                if ok {
                    let mut remaining = eat_bytes;
                    while remaining > 0 {
                        let ch = c.peek_char().unwrap();
                        remaining -= ch.len_utf8();
                        c.bump();
                    }
                    continue;
                }
            }
            if !progressed {
                break;
            }
        }

        let Some(ch) = c.peek_char() else { break };
        if ch == '#' || ch == '\n' || (ch == '\r' && c.peek_nth(1) == Some('\n')) {
            out.push(scan_nl(&mut c));
            continue;
        }

        let sl = c.line;
        let sc = c.col;
        let start = c.pos;

        // strings (normal or raw-prefixed)
        if ch == 'r' || ch == 'R' {
            if let Some(q @ ('"' | '\'')) = c.peek_nth(1) {
                let is_triple = c.peek_nth(2) == Some(q) && c.peek_nth(3) == Some(q);
                let tok = if is_triple {
                    c.bump(); // r prefix
                    let mut t = scan_long_string_after_prefix(&mut c, q, sl, sc, start)?;
                    t.line = sl;
                    t.column = sc;
                    t
                } else {
                    // consume r then scan
                    c.bump();
                    let mut t = scan_regular_string_after_prefix(&mut c, true, q, sl, sc, start)?;
                    t.line = sl;
                    t.column = sc;
                    t
                };
                out.push(tok);
                continue;
            }
        }
        if ch == '"' || ch == '\'' {
            let is_triple = c.peek_nth(1) == Some(ch) && c.peek_nth(2) == Some(ch);
            let tok = if is_triple {
                scan_long_string(&mut c, false, ch)?
            } else {
                scan_regular_string(&mut c, false, ch)?
            };
            out.push(tok);
            continue;
        }

        if ch.is_ascii_digit() {
            out.push(scan_number(&mut c));
            continue;
        }
        if ch == '.' {
            if let Some(next) = c.peek_nth(1) {
                if next.is_ascii_digit() {
                    out.push(scan_number(&mut c));
                    continue;
                }
            }
        }

        if is_name_start(ch) {
            while let Some(cc) = c.peek_char() {
                if is_name_continue(cc) {
                    c.bump();
                } else {
                    break;
                }
            }
            let word = &src[start..c.pos];
            let kind = keyword_kind(word).unwrap_or("NAME");
            out.push(mk_token(kind, word.to_string(), sl, sc, c.line, c.col));
            continue;
        }

        // punctuation / operators, longest first
        let rest = c.rest();
        let (kind, text) = if rest.starts_with("**=") {
            ("POWEQ", "**=")
        } else if rest.starts_with("<<=") {
            ("LSHIFTEQ", "<<=")
        } else if rest.starts_with(">>=") {
            ("RSHIFTEQ", ">>=")
        } else if rest.starts_with("...") {
            ("ELLIPSIS", "...")
        } else if rest.starts_with("==") {
            ("EQEQ", "==")
        } else if rest.starts_with("!=") {
            ("NEQ", "!=")
        } else if rest.starts_with("<=") {
            ("LEQ", "<=")
        } else if rest.starts_with(">=") {
            ("GEQ", ">=")
        } else if rest.starts_with("<<") {
            ("LSHIFT", "<<")
        } else if rest.starts_with(">>") {
            ("RSHIFT", ">>")
        } else if rest.starts_with("**") {
            ("POW", "**")
        } else if rest.starts_with("&&") {
            ("ANDAND", "&&")
        } else if rest.starts_with("||") {
            ("OROR", "||")
        } else if rest.starts_with("+=") {
            ("PLUSEQ", "+=")
        } else if rest.starts_with("-=") {
            ("MINUSEQ", "-=")
        } else if rest.starts_with("*=") {
            ("STAREQ", "*=")
        } else if rest.starts_with("/=") {
            ("SLASHEQ", "/=")
        } else if rest.starts_with("%=") {
            ("PERCENTEQ", "%=")
        } else if rest.starts_with("&=") {
            ("AMPEQ", "&=")
        } else if rest.starts_with("|=") {
            ("VBAREQ", "|=")
        } else if rest.starts_with("^=") {
            ("CAREQ", "^=")
        } else if rest.starts_with("->") {
            ("ARROW", "->")
        } else if rest.starts_with("..") {
            ("DOTDOT", "..")
        } else {
            match ch {
                '(' => ("LPAR", "("),
                ')' => ("RPAR", ")"),
                '[' => ("LSQB", "["),
                ']' => ("RSQB", "]"),
                '{' => ("LBRACE", "{"),
                '}' => ("RBRACE", "}"),
                ',' => ("COMMA", ","),
                ':' => ("COLON", ":"),
                ';' => ("SEMICOLON", ";"),
                '.' => ("DOT", "."),
                '@' => ("AT", "@"),
                '$' => ("DOLLAR", "$"),
                '^' => ("CIRCUMFLEX", "^"),
                '&' => ("AMPERSAND", "&"),
                '|' => ("VBAR", "|"),
                '~' => ("TILDE", "~"),
                '+' => ("PLUS", "+"),
                '-' => ("MINUS", "-"),
                '*' => ("STAR", "*"),
                '/' => ("SLASH", "/"),
                '%' => ("PERCENT", "%"),
                '=' => ("EQUAL", "="),
                '!' => ("BANG", "!"),
                '<' => ("LESSTHAN", "<"),
                '>' => ("MORETHAN", ">"),
                _ => {
                    return Err(LexError::new(
                        format!("Unexpected character '{}'", ch),
                        sl,
                        sc,
                    ));
                }
            }
        };
        for _ in 0..text.chars().count() {
            c.bump();
        }
        out.push(mk_token(kind, text.to_string(), sl, sc, c.line, c.col));
    }
    Ok(out)
}

fn scan_long_string_after_prefix(
    c: &mut Cursor,
    quote: char,
    sl: usize,
    sc: usize,
    start_byte: usize,
) -> Result<Token, LexError> {
    c.bump_n(3);
    let mut backslashes = 0usize;
    loop {
        match c.peek_char() {
            None => return Err(LexError::new("Unterminated string", sl, sc)),
            Some(ch) => {
                if ch == quote && c.peek_nth(1) == Some(quote) && c.peek_nth(2) == Some(quote) {
                    if backslashes % 2 == 0 {
                        c.bump_n(3);
                        return Ok(mk_token(
                            "LONG_RSTRING",
                            c.src[start_byte..c.pos].to_string(),
                            sl,
                            sc,
                            c.line,
                            c.col,
                        ));
                    }
                }
                if ch == '\\' {
                    backslashes += 1;
                } else {
                    backslashes = 0;
                }
                c.bump();
            }
        }
    }
}

// helper used for raw strings: r was consumed before calling; scans opening quote onwards
fn scan_regular_string_after_prefix(
    c: &mut Cursor,
    raw: bool,
    quote: char,
    sl: usize,
    sc: usize,
    start_byte: usize,
) -> Result<Token, LexError> {
    c.bump(); // opening quote
    let mut backslashes = 0usize;
    loop {
        match c.peek_char() {
            None | Some('\n') | Some('\r') => {
                return Err(LexError::new("Unterminated string", sl, sc));
            }
            Some(ch) => {
                if ch == quote && backslashes % 2 == 0 {
                    c.bump();
                    let kind = if raw {
                        "REGULAR_RSTRING"
                    } else {
                        "REGULAR_STRING"
                    };
                    return Ok(mk_token(
                        kind,
                        c.src[start_byte..c.pos].to_string(),
                        sl,
                        sc,
                        c.line,
                        c.col,
                    ));
                }
                if ch == '\\' {
                    backslashes += 1;
                } else {
                    backslashes = 0;
                }
                c.bump();
            }
        }
    }
}

fn borrow_pos(kind: &str, value: &str, t: &Token) -> Token {
    Token {
        kind: kind.to_string(),
        value: value.to_string(),
        line: t.line,
        column: t.column,
        end_line: t.end_line,
        end_column: t.end_column,
    }
}

fn dedent_token(t: &Token) -> Token {
    Token {
        kind: "_DEDENT".to_string(),
        value: String::new(),
        line: t.line,
        column: t.column,
        end_line: t.end_line,
        end_column: t.end_column,
    }
}

fn indent_str_of(t: &Token) -> &str {
    match t.value.rsplit_once('\n') {
        Some((_, after)) => after,
        None => "",
    }
}

fn indentation_width(s: &str) -> usize {
    let mut n = 0usize;
    for ch in s.chars() {
        if ch == ' ' {
            n += 1;
        } else if ch == '\t' {
            n += 4;
        }
    }
    n
}

fn in_multiline_lambda(undedented: &HashMap<usize, usize>, paren_level: usize) -> bool {
    undedented.get(&paren_level).copied().unwrap_or(0) > 0
}

fn dedent_lambda_at_token(
    had_newline: bool,
    token: &Token,
    indent_level: &mut Vec<usize>,
    undedented: &mut HashMap<usize, usize>,
    paren_level: usize,
    out: &mut Vec<Token>,
) {
    indent_level.pop();
    let entry = undedented.entry(paren_level).or_insert(0);
    if *entry > 0 {
        *entry -= 1;
    }
    if !had_newline {
        out.push(borrow_pos("_NL", "N/A", token));
    }
    out.push(borrow_pos("_DEDENT", "N/A", token));
}

fn just_after_lambda_header(processed: &[Token]) -> bool {
    let mut i = processed.len();
    // skip trailing _NL tokens
    while i > 0 && processed[i - 1].kind == "_NL" {
        i -= 1;
    }
    if i == 0 || processed[i - 1].kind != "COLON" {
        return false;
    }
    i -= 1;
    // handle optional return type (arrow + type tokens)
    let after_colon = i;
    let mut k = i;
    let mut saw_arrow = false;
    while k > 0 {
        let t = &processed[k - 1];
        if t.kind == "ARROW" || t.value == "->" {
            saw_arrow = true;
            k -= 1;
            break;
        }
        if matches!(
            t.kind.as_str(),
            "NAME" | "DOT" | "LSQB" | "RSQB" | "COMMA" | "TYPE_HINT" | "_NL" | "GET" | "SET"
        ) {
            k -= 1;
            continue;
        }
        break;
    }
    let j = if saw_arrow { k } else { after_colon };
    if j == 0 || processed[j - 1].kind != "RPAR" {
        return false;
    }
    // match parentheses backwards
    let mut idx = j - 1; // index of RPAR
    let mut depth = 1usize;
    while idx > 0 {
        idx -= 1;
        let kind = processed[idx].kind.as_str();
        if kind == "RPAR" {
            depth += 1;
        } else if kind == "LPAR" {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
    }
    if depth != 0 {
        return false;
    }
    // idx is matching LPAR; walk back past optional lambda NAME / _NL to FUNC
    let mut k2 = idx;
    loop {
        if k2 == 0 {
            return false;
        }
        k2 -= 1;
        let t = &processed[k2];
        if t.kind == "FUNC" || t.value == "func" {
            return true;
        }
        if t.kind == "NAME" || t.kind == "_NL" {
            continue;
        }
        return false;
    }
}

fn postlex(raw: Vec<Token>) -> Result<Vec<Token>, LexError> {
    let mut out: Vec<Token> = Vec::new();
    let mut processed: Vec<Token> = Vec::new();
    let mut paren_level: usize = 0;
    let mut indent_level: Vec<usize> = vec![0];
    let mut undedented: HashMap<usize, usize> = HashMap::new();
    let mut had_newline = false;

    let emit = |p: Token,
                out: &mut Vec<Token>,
                paren_level: usize,
                indent_level: &mut Vec<usize>,
                undedented: &mut HashMap<usize, usize>,
                had_newline: &mut bool| {
        if p.kind == "RPAR" || p.kind == "RSQB" || p.kind == "RBRACE" || p.kind == "COMMA" {
            while in_multiline_lambda(undedented, paren_level) {
                dedent_lambda_at_token(
                    *had_newline,
                    &p,
                    indent_level,
                    undedented,
                    paren_level,
                    out,
                );
                *had_newline = false;
            }
        }
        *had_newline = p.kind == "_NL";
        out.push(p);
    };

    for tok in raw {
        processed.push(tok.clone());
        if tok.kind == "_NL" {
            // generate handled NL tokens
            let mut handled: Vec<Token> = Vec::new();
            if paren_level > 0 {
                let indent_str = indent_str_of(&tok).to_string();
                let indent = indentation_width(&indent_str);
                let just_lambda = just_after_lambda_header(&processed);
                let in_lambda = in_multiline_lambda(&undedented, paren_level);
                if indent > *indent_level.last().unwrap() && (just_lambda || in_lambda) {
                    indent_level.push(indent);
                    *undedented.entry(paren_level).or_insert(0) += 1;
                    handled.push(tok.clone());
                    handled.push(borrow_pos("_INDENT", &indent_str, &tok));
                } else if indent <= *indent_level.last().unwrap() && in_lambda {
                    handled.push(tok.clone());
                    while indent < *indent_level.last().unwrap()
                        && in_multiline_lambda(&undedented, paren_level)
                    {
                        indent_level.pop();
                        if let Some(v) = undedented.get_mut(&paren_level) {
                            if *v > 0 {
                                *v -= 1;
                            }
                        }
                        handled.push(dedent_token(&tok));
                        if in_multiline_lambda(&undedented, paren_level) {
                            handled.push(tok.clone());
                        }
                    }
                }
            } else {
                let indent_str = indent_str_of(&tok).to_string();
                let indent = indentation_width(&indent_str);
                handled.push(tok.clone());
                if indent > *indent_level.last().unwrap() {
                    indent_level.push(indent);
                    handled.push(borrow_pos("_INDENT", &indent_str, &tok));
                } else {
                    while indent < *indent_level.last().unwrap() {
                        indent_level.pop();
                        // subclass replaces each super DEDENT with custom DEDENT + NL
                        handled.push(dedent_token(&tok));
                        handled.push(tok.clone());
                    }
                    if indent != *indent_level.last().unwrap() {
                        return Err(LexError::new(
                            format!(
                                "Unexpected dedent to column {} (expected {})",
                                indent,
                                indent_level.last().unwrap()
                            ),
                            tok.line,
                            tok.column,
                        ));
                    }
                }
            }
            for p in handled {
                emit(
                    p,
                    &mut out,
                    paren_level,
                    &mut indent_level,
                    &mut undedented,
                    &mut had_newline,
                );
            }
        } else {
            emit(
                tok.clone(),
                &mut out,
                paren_level,
                &mut indent_level,
                &mut undedented,
                &mut had_newline,
            );
            if tok.kind == "LPAR" || tok.kind == "LSQB" || tok.kind == "LBRACE" {
                paren_level += 1;
            } else if tok.kind == "RPAR" || tok.kind == "RSQB" || tok.kind == "RBRACE" {
                if paren_level == 0 {
                    return Err(LexError::new(
                        "Unmatched closing bracket",
                        tok.line,
                        tok.column,
                    ));
                }
                paren_level -= 1;
            }
        }
    }
    while indent_level.len() > 1 {
        indent_level.pop();
        out.push(Token {
            kind: "_DEDENT".to_string(),
            value: String::new(),
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
        });
    }
    Ok(out)
}

pub fn lex(code: &str) -> Result<Vec<Token>, LexError> {
    let raw = raw_lex(code)?;
    postlex(raw)
}
