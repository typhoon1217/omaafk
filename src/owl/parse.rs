//! The OWL grammar (a port of Owl.js `Parser`): a widget is a body of declarations,
//! properties, handlers and nodes; expressions are QML-like.

use super::lex::{Part, Tok, Token, err, lex};
use std::rc::Rc;

pub type E = Rc<Expr>;

#[derive(Debug)]
pub enum Expr {
    Lit(super::value::Value),
    Interp(Vec<E>),
    Name(Rc<str>),
    List(Vec<E>),
    Map(Vec<(Rc<str>, E)>),
    Call { name: Rc<str>, args: Vec<E>, named: Vec<(Rc<str>, E)> },
    Member(E, Rc<str>),
    Index(E, E),
    Unary(&'static str, E),
    Bin(&'static str, E, E),
    Cond(E, E, E),
    Lambda(Rc<[Rc<str>]>, E),
}

#[derive(Debug, Default)]
pub struct Body {
    pub props: Vec<(Rc<str>, E)>,
    pub handlers: Vec<Rc<str>>,
    pub items: Vec<Item>,
    pub decls: Vec<Decl>,
}

#[derive(Debug)]
pub enum Item {
    Node { kind: Rc<str>, body: Rc<Body> },
    Call { call: E, body: Option<Rc<Body>> },
    If { cond: E, then: Rc<Body>, orelse: Option<Rc<Body>> },
    For { name: Rc<str>, index: Option<Rc<str>>, list: E, body: Rc<Body> },
    Let { name: Rc<str>, value: E },
}

/// `key: expr` pairs of a block
pub type Fields = Vec<(Rc<str>, E)>;

#[derive(Debug)]
pub enum Decl {
    Source {
        name: Rc<str>,
        expr: E,
        every: Option<E>,
        json: bool,
        timeout: Option<E>,
    },
    State {
        name: Rc<str>,
        init: E,
    },
    Let {
        name: Rc<str>,
        value: E,
    },
    Asset {
        name: Rc<str>,
        base64: String,
    },
    Component {
        name: Rc<str>,
        params: Vec<(Rc<str>, Option<E>)>,
        body: Rc<Body>,
    },
    Block {
        kind: Rc<str>,
        fields: Vec<(Rc<str>, E)>,
    },
    Strings(Vec<(Rc<str>, Fields)>),
    /// `when c { }`, `on x { }`, `every 5m { }`, `at ... { }`: run their statements on a change
    Trigger {
        kind: Rc<str>,
        arg: E,
        body: Rc<Vec<Stmt>>,
    },
}

/// A handler's statement: only what changes state runs; taps, toasts and the like do nothing here
#[derive(Debug)]
pub enum Stmt {
    Assign(Rc<str>, E),
    Let(Rc<str>, E),
    If(E, Vec<Stmt>, Vec<Stmt>),
    Expr(E),
}

#[derive(Debug)]
pub struct Widget {
    pub name: String,
    pub body: Body,
}

const DECLS: [&str; 8] = ["source", "state", "let", "asset", "component", "meta", "requires", "strings"];
const BLOCK_DECLS: [&str; 3] = ["meta", "requires", "strings"];
const TRIGGERS: [&str; 4] = ["every", "at", "when", "on"];
const LEVELS: [&[&str]; 7] =
    [&["??"], &["||"], &["&&"], &["==", "!="], &["<", "<=", ">", ">="], &["+", "-"], &["*", "/", "%"]];

struct P<'a> {
    src: &'a str,
    t: Vec<Token>,
    p: usize,
}

pub fn parse(src: &str) -> Result<Widget, String> {
    let mut p = P { src, t: lex(src, 0, src.len())?, p: 0 };
    p.widget()
}

impl P<'_> {
    fn t(&self) -> &Token {
        &self.t[self.p]
    }
    fn peek(&self, n: usize) -> &Token {
        &self.t[(self.p + n).min(self.t.len() - 1)]
    }
    fn next(&mut self) -> Token {
        let t = self.t[self.p].clone();
        if self.p < self.t.len() - 1 {
            self.p += 1;
        }
        t
    }
    fn is_p(t: &Token, s: &str) -> bool {
        matches!(&t.tok, Tok::Punct(p) if *p == s)
    }
    fn is_id(t: &Token, w: &str) -> bool {
        matches!(&t.tok, Tok::Ident(i) if &**i == w)
    }
    fn fail<T>(&self, msg: impl Into<String>) -> Result<T, String> {
        Err(err(msg, self.t().pos))
    }
    fn desc(t: &Token) -> String {
        match &t.tok {
            Tok::Eof => "end of file".into(),
            Tok::Str(_) => "string".into(),
            Tok::Ident(i) => format!("'{i}'"),
            Tok::Punct(p) => format!("'{p}'"),
            _ => "a number".into(),
        }
    }
    fn punct(&mut self, s: &str) -> Result<(), String> {
        if !Self::is_p(self.t(), s) {
            return self.fail(format!("expected '{s}', found {}", Self::desc(self.t())));
        }
        self.next();
        Ok(())
    }
    fn accept(&mut self, s: &str) -> bool {
        if Self::is_p(self.t(), s) {
            self.next();
            true
        } else {
            false
        }
    }
    fn ident(&mut self) -> Result<Rc<str>, String> {
        match &self.t().tok {
            Tok::Ident(i) => {
                let i = i.clone();
                self.next();
                Ok(i)
            }
            _ => self.fail(format!("expected a name, found {}", Self::desc(self.t()))),
        }
    }
    fn lit_string(&mut self) -> Result<String, String> {
        match &self.t().tok {
            Tok::Str(parts) if parts.len() == 1 => {
                if let Part::Lit(s) = &parts[0] {
                    let s = s.clone();
                    self.next();
                    return Ok(s);
                }
                self.fail("expected a plain string")
            }
            _ => self.fail("expected a plain string"),
        }
    }

    fn widget(&mut self) -> Result<Widget, String> {
        let kind = match &self.t().tok {
            Tok::Ident(i) => i.to_string(),
            _ => String::new(),
        };
        match kind.as_str() {
            "widget" | "face" => {}
            "app" | "panel" | "keybar" | "strip" | "wallpaper" => {
                return self.fail(format!("this is a {kind}, which only the launcher can show"));
            }
            _ => return self.fail("an owl file starts with: widget \"name\" {"),
        }
        self.next();
        let name = if matches!(self.t().tok, Tok::Str(_)) { self.lit_string()? } else { String::new() };
        self.punct("{")?;
        let body = self.body(true)?;
        self.punct("}")?;
        Ok(Widget { name, body })
    }

    fn body(&mut self, top: bool) -> Result<Body, String> {
        let mut b = Body::default();
        while !Self::is_p(self.t(), "}") && self.t().tok != Tok::Eof {
            if self.accept(";") {
                continue;
            }
            let Tok::Ident(word) = self.t().tok.clone() else {
                return self.fail(format!("expected a property, node or declaration, found {}", Self::desc(self.t())));
            };
            let after = self.peek(1).clone();
            if TRIGGERS.contains(&&*word) && !Self::is_p(&after, ":") && !Self::is_p(&after, "{") {
                // `every 5m { ... }`, `on x { ... }`, `when c { ... }`
                self.next();
                let arg = self.expr()?;
                while matches!(self.t().tok, Tok::Ident(_)) && !self.t().nl {
                    self.next();
                }
                let body = Rc::new(self.handler()?);
                b.decls.push(Decl::Trigger { kind: word, arg, body });
            } else if &*word == "if" {
                b.items.push(self.if_item()?);
            } else if &*word == "for" {
                b.items.push(self.for_item()?);
            } else if &*word == "animate" && matches!(after.tok, Tok::Ident(_)) {
                self.next();
                self.ident()?;
                self.punct(":")?;
                self.expr()?;
            } else if &*word == "let" && !top && matches!(after.tok, Tok::Ident(_)) {
                self.next();
                let name = self.ident()?;
                self.punct("=")?;
                b.items.push(Item::Let { name, value: self.expr()? });
            } else if DECLS.contains(&&*word)
                && (matches!(after.tok, Tok::Ident(_)) || (BLOCK_DECLS.contains(&&*word) && Self::is_p(&after, "{")))
            {
                b.decls.push(self.decl()?);
            } else if Self::is_p(&after, ":") {
                self.next();
                self.next();
                let w = word.as_bytes();
                if w.len() > 2 && w.starts_with(b"on") && w[2].is_ascii_uppercase() {
                    self.handler()?;
                    b.handlers.push(word);
                } else {
                    b.props.push((word, self.expr()?));
                }
            } else if Self::is_p(&after, "{") {
                self.next();
                self.next();
                let nb = self.body(false)?;
                self.punct("}")?;
                b.items.push(Item::Node { kind: word, body: Rc::new(nb) });
            } else {
                if !Self::is_p(&after, "(") || after.nl {
                    return Err(err(format!("expected ':' or '{{' after '{word}'"), after.pos));
                }
                let call = self.primary()?;
                let body = if Self::is_p(self.t(), "{") && !self.t().nl {
                    self.next();
                    let cb = self.body(false)?;
                    self.punct("}")?;
                    Some(Rc::new(cb))
                } else {
                    None
                };
                b.items.push(Item::Call { call, body });
            }
        }
        Ok(b)
    }

    fn if_item(&mut self) -> Result<Item, String> {
        self.next();
        let cond = self.expr()?;
        self.punct("{")?;
        let then = Rc::new(self.body(false)?);
        self.punct("}")?;
        let mut orelse = None;
        if Self::is_id(self.t(), "else") {
            self.next();
            if Self::is_id(self.t(), "if") {
                orelse = Some(Rc::new(Body { items: vec![self.if_item()?], ..Default::default() }));
            } else {
                self.punct("{")?;
                orelse = Some(Rc::new(self.body(false)?));
                self.punct("}")?;
            }
        }
        Ok(Item::If { cond, then, orelse })
    }

    fn for_item(&mut self) -> Result<Item, String> {
        self.next();
        let name = self.ident()?;
        let index = if self.accept(",") { Some(self.ident()?) } else { None };
        if !Self::is_id(self.t(), "in") {
            return self.fail("expected 'in'");
        }
        self.next();
        let list = self.expr()?;
        if Self::is_id(self.t(), "key") {
            self.next();
            self.expr()?;
        }
        self.punct("{")?;
        let body = Rc::new(self.body(false)?);
        self.punct("}")?;
        Ok(Item::For { name, index, list, body })
    }

    fn decl(&mut self) -> Result<Decl, String> {
        let kw = self.ident()?;
        if &*kw == "strings" {
            // `strings { en { feels: "feels" } id { feels: "terasa" } }`: texts per language, read as str.x
            self.punct("{")?;
            let mut sets = Vec::new();
            while !Self::is_p(self.t(), "}") {
                if self.accept(";") || self.accept(",") {
                    continue;
                }
                let lang = self.ident()?;
                self.punct("{")?;
                let mut fields = Vec::new();
                while !Self::is_p(self.t(), "}") {
                    if self.accept(";") || self.accept(",") {
                        continue;
                    }
                    let f = self.ident()?;
                    self.punct(":")?;
                    fields.push((f, self.expr()?));
                }
                self.punct("}")?;
                sets.push((lang, fields));
            }
            self.punct("}")?;
            return Ok(Decl::Strings(sets));
        }
        if BLOCK_DECLS.contains(&&*kw) {
            self.punct("{")?;
            let mut fields = Vec::new();
            while !Self::is_p(self.t(), "}") {
                if self.accept(";") || self.accept(",") {
                    continue;
                }
                let f = self.ident()?;
                self.punct(":")?;
                fields.push((f, self.expr()?));
            }
            self.punct("}")?;
            return Ok(Decl::Block { kind: kw, fields });
        }
        let name = self.ident()?;
        if &*kw == "component" {
            let mut params = Vec::new();
            if self.accept("(") {
                while !Self::is_p(self.t(), ")") {
                    let pn = self.ident()?;
                    let def = if self.accept("=") { Some(self.expr()?) } else { None };
                    params.push((pn, def));
                    if !self.accept(",") {
                        break;
                    }
                }
                self.punct(")")?;
            }
            self.punct("{")?;
            let body = Rc::new(self.body(false)?);
            self.punct("}")?;
            return Ok(Decl::Component { name, params, body });
        }
        self.punct("=")?;
        let trailing = |s: &mut Self, words: &[&str]| {
            while let Tok::Ident(w) = &s.t().tok {
                if s.t().nl || !words.contains(&&**w) {
                    break;
                }
                s.next();
            }
        };
        match &*kw {
            "let" => {
                let value = self.expr()?;
                trailing(self, &["persist"]);
                Ok(Decl::Let { name, value })
            }
            "state" => {
                let init = self.expr()?;
                trailing(self, &["persist", "secret"]);
                Ok(Decl::State { name, init })
            }
            "asset" => {
                if !Self::is_id(self.t(), "base64") {
                    return self.fail("expected base64\"...\"");
                }
                self.next();
                let s = self.lit_string()?;
                Ok(Decl::Asset { name, base64: s.split_whitespace().collect() })
            }
            _ => {
                let expr = self.expr()?;
                let (mut every, mut json, mut timeout) = (None, false, None);
                while let Tok::Ident(w) = self.t().tok.clone() {
                    if self.t().nl {
                        break;
                    }
                    match &*w {
                        "timeout" => {
                            self.next();
                            timeout = Some(self.unary()?);
                        }
                        "every" => {
                            self.next();
                            every = Some(self.unary()?);
                        }
                        "json" => {
                            self.next();
                            json = true;
                        }
                        "status" | "optional" => {
                            self.next();
                        }
                        _ => break,
                    }
                }
                Ok(Decl::Source { name, expr, every, json, timeout })
            }
        }
    }

    // statements of a handler
    fn handler(&mut self) -> Result<Vec<Stmt>, String> {
        if Self::is_p(self.t(), "{") { self.block() } else { Ok(vec![self.stmt()?]) }
    }
    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.punct("{")?;
        let mut out = Vec::new();
        while !Self::is_p(self.t(), "}") {
            if self.t().tok == Tok::Eof {
                return self.fail("expected '}'");
            }
            if self.accept(";") {
                continue;
            }
            out.push(self.stmt()?);
        }
        self.punct("}")?;
        Ok(out)
    }
    fn stmt(&mut self) -> Result<Stmt, String> {
        if let Tok::Ident(name) = self.t().tok.clone()
            && Self::is_p(self.peek(1), "=")
        {
            self.next();
            self.next();
            return Ok(Stmt::Assign(name, self.expr()?));
        }
        if Self::is_id(self.t(), "if") {
            self.next();
            let c = self.expr()?;
            let then = self.block()?;
            let mut orelse = Vec::new();
            if Self::is_id(self.t(), "else") {
                self.next();
                orelse = if Self::is_id(self.t(), "if") { vec![self.stmt()?] } else { self.block()? };
            }
            return Ok(Stmt::If(c, then, orelse));
        }
        if Self::is_id(self.t(), "let") && matches!(self.peek(1).tok, Tok::Ident(_)) && Self::is_p(self.peek(2), "=") {
            self.next();
            let name = self.ident()?;
            self.next();
            return Ok(Stmt::Let(name, self.expr()?));
        }
        Ok(Stmt::Expr(self.expr()?))
    }

    pub fn expr(&mut self) -> Result<E, String> {
        let c = self.binary(0)?;
        if self.accept("?") {
            let a = self.expr()?;
            self.punct(":")?;
            let b = self.expr()?;
            return Ok(Rc::new(Expr::Cond(c, a, b)));
        }
        Ok(c)
    }

    fn binary(&mut self, level: usize) -> Result<E, String> {
        let mut left = self.unary()?;
        loop {
            let Tok::Punct(op) = self.t().tok else { return Ok(left) };
            let Some(at) = LEVELS.iter().position(|ops| ops.contains(&op)) else { return Ok(left) };
            if at < level {
                return Ok(left);
            }
            self.next();
            let right = self.binary(at + 1)?;
            left = Rc::new(Expr::Bin(op, left, right));
        }
    }

    fn unary(&mut self) -> Result<E, String> {
        if let Tok::Punct(op @ ("!" | "-")) = self.t().tok {
            self.next();
            let e = self.unary()?;
            return Ok(Rc::new(Expr::Unary(op, e)));
        }
        let p = self.primary()?;
        self.postfix(p)
    }

    fn postfix(&mut self, mut e: E) -> Result<E, String> {
        loop {
            if Self::is_p(self.t(), ".") {
                self.next();
                let name: Rc<str> = match &self.t().tok {
                    Tok::Num(n) => {
                        let s = format!("{n}");
                        self.next();
                        Rc::from(s)
                    }
                    _ => self.ident()?,
                };
                if Self::is_p(self.t(), "(") && !self.t().nl {
                    let (mut args, named) = self.args()?;
                    args.insert(0, e);
                    e = Rc::new(Expr::Call { name, args, named });
                } else {
                    e = Rc::new(Expr::Member(e, name));
                }
            } else if Self::is_p(self.t(), "[") && !self.t().nl {
                self.next();
                let i = self.expr()?;
                self.punct("]")?;
                e = Rc::new(Expr::Index(e, i));
            } else {
                return Ok(e);
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn args(&mut self) -> Result<(Vec<E>, Vec<(Rc<str>, E)>), String> {
        self.punct("(")?;
        let (mut args, mut named) = (Vec::new(), Vec::new());
        while !Self::is_p(self.t(), ")") {
            if matches!(self.t().tok, Tok::Ident(_)) && Self::is_p(self.peek(1), ":") {
                let n = self.ident()?;
                self.next();
                named.push((n, self.expr()?));
            } else {
                args.push(self.expr()?);
            }
            if !self.accept(",") {
                break;
            }
        }
        self.punct(")")?;
        Ok((args, named))
    }

    fn lambda_ahead(&self) -> bool {
        if matches!(self.t().tok, Tok::Ident(_)) {
            return Self::is_p(self.peek(1), "=>");
        }
        if !Self::is_p(self.t(), "(") {
            return false;
        }
        let mut n = 1;
        loop {
            let tok = self.peek(n);
            if Self::is_p(tok, ")") {
                return Self::is_p(self.peek(n + 1), "=>");
            }
            if !matches!(tok.tok, Tok::Ident(_)) && !Self::is_p(tok, ",") {
                return false;
            }
            n += 1;
        }
    }

    fn primary(&mut self) -> Result<E, String> {
        use super::value::Value;
        if self.lambda_ahead() {
            let mut params = Vec::new();
            if !self.accept("(") {
                params.push(self.ident()?);
            } else {
                while !Self::is_p(self.t(), ")") {
                    params.push(self.ident()?);
                    if !self.accept(",") {
                        break;
                    }
                }
                self.punct(")")?;
            }
            self.punct("=>")?;
            let body = self.expr()?;
            return Ok(Rc::new(Expr::Lambda(params.into(), body)));
        }
        let tok = self.t().clone();
        match tok.tok {
            Tok::Ident(name) => {
                self.next();
                match &*name {
                    "null" => return Ok(Rc::new(Expr::Lit(Value::Null))),
                    "true" => return Ok(Rc::new(Expr::Lit(Value::Bool(true)))),
                    "false" => return Ok(Rc::new(Expr::Lit(Value::Bool(false)))),
                    _ => {}
                }
                if Self::is_p(self.t(), "(") && !self.t().nl {
                    let (args, named) = self.args()?;
                    return Ok(Rc::new(Expr::Call { name, args, named }));
                }
                Ok(Rc::new(Expr::Name(name)))
            }
            Tok::Str(parts) => {
                self.next();
                if let [Part::Lit(s)] = parts.as_slice() {
                    return Ok(Rc::new(Expr::Lit(Value::str(s))));
                }
                let mut out = Vec::new();
                for part in parts {
                    match part {
                        Part::Lit(s) => out.push(Rc::new(Expr::Lit(Value::str(&s)))),
                        Part::Code(a, b) => {
                            let mut sub = P { src: self.src, t: lex(self.src, a, b)?, p: 0 };
                            out.push(sub.expr()?);
                            if sub.t().tok != Tok::Eof {
                                return Err(err("unexpected text in ${...}", a));
                            }
                        }
                    }
                }
                Ok(Rc::new(Expr::Interp(out)))
            }
            Tok::Num(n) => {
                self.next();
                Ok(Rc::new(Expr::Lit(Value::Num(n))))
            }
            Tok::Pair(a, b) => {
                self.next();
                Ok(Rc::new(Expr::Lit(Value::list(vec![Value::Num(a), Value::Num(b)]))))
            }
            Tok::Color(c) => {
                self.next();
                Ok(Rc::new(Expr::Lit(Value::Color(c))))
            }
            Tok::Punct("(") => {
                self.next();
                let e = self.expr()?;
                self.punct(")")?;
                Ok(e)
            }
            Tok::Punct("[") => {
                self.next();
                let mut items = Vec::new();
                while !Self::is_p(self.t(), "]") {
                    items.push(self.expr()?);
                    if !self.accept(",") {
                        break;
                    }
                }
                self.punct("]")?;
                Ok(Rc::new(Expr::List(items)))
            }
            Tok::Punct("{") => {
                self.next();
                let mut entries = Vec::new();
                while !Self::is_p(self.t(), "}") {
                    let key: Rc<str> = match &self.t().tok {
                        Tok::Ident(i) => {
                            let i = i.clone();
                            self.next();
                            i
                        }
                        Tok::Str(_) => Rc::from(self.lit_string()?),
                        _ => return self.fail("expected a key"),
                    };
                    self.punct(":")?;
                    entries.push((key, self.expr()?));
                    if !self.accept(",") {
                        self.accept(";");
                    }
                }
                self.punct("}")?;
                Ok(Rc::new(Expr::Map(entries)))
            }
            Tok::Eof => self.fail("expected a value, found end of file"),
            _ => self.fail(format!("expected a value, found {}", Self::desc(&tok))),
        }
    }
}
