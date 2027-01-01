// Hand-written port of script: tokens and names borrow from the source, the tree is boxed, scopes live on the stack.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum Kind { Number, Text, Name, Keyword, Op, End }
#[derive(Clone, Copy)]
struct Token<'a> { kind: Kind, text: &'a str, line: u32 }
const KEYWORDS: [&str; 8] = ["let", "fn", "if", "else", "while", "return", "true", "false"];

fn lex(source: &str) -> Vec<Token<'_>> {
    let s = source.as_bytes();
    let (mut at, mut line, mut tokens) = (0, 1, Vec::new());
    loop {
        while at < s.len() && matches!(s[at], b'\n' | b' ' | b'\t') { if s[at] == b'\n' { line += 1; } at += 1; }
        let start = at;
        let Some(&c) = s.get(at) else { tokens.push(Token { kind: Kind::End, text: "", line }); return tokens };
        let run = |mut at: usize, f: fn(u8) -> bool| { while at < s.len() && f(s[at]) { at += 1; } at };
        let letter = |c: u8| c.is_ascii_alphabetic() || c == b'_';
        let (kind, text) = if c.is_ascii_digit() { at = run(at, |c| c.is_ascii_digit()); (Kind::Number, &source[start..at]) }
        else if letter(c) { at = run(at, letter); let text = &source[start..at]; (if KEYWORDS.contains(&text) { Kind::Keyword } else { Kind::Name }, text) }
        else if c == b'"' { at = run(at + 1, |c| c != b'"') + 1; (Kind::Text, &source[start + 1..at - 1]) }
        else if matches!(c, b'=' | b'!' | b'<' | b'>') && s.get(at + 1) == Some(&b'=') { at += 2; (Kind::Op, &source[start..at]) }
        else { at += 1; (Kind::Op, &source[start..at]) };
        tokens.push(Token { kind, text, line });
    }
}

#[derive(Clone, PartialEq)]
enum Value { Null, Number(f64), Bool(bool), Text(Rc<str>) }
impl std::fmt::Display for Value { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { match self { Value::Null => f.write_str("null"), Value::Number(n) => write!(f, "{n}"), Value::Bool(b) => write!(f, "{b}"), Value::Text(t) => f.write_str(t) } } }
#[derive(Clone, Copy, PartialEq)]
enum Op { Eq, Ne, Lt, Gt, Le, Ge, Add, Sub, Mul, Div, Rem }
enum Expr<'a> { Literal(Value), Variable(&'a str), Binary(Op, Box<(Expr<'a>, Expr<'a>)>), Call(&'a str, Vec<Expr<'a>>) }
enum Stmt<'a> { Let(&'a str, Expr<'a>), Assign(&'a str, Expr<'a>), If(Expr<'a>, Vec<Stmt<'a>>, Vec<Stmt<'a>>), While(Expr<'a>, Vec<Stmt<'a>>), Function(&'a str, Function<'a>), Return(Expr<'a>), Expression(Expr<'a>) }
struct Function<'a> { params: Vec<&'a str>, body: Vec<Stmt<'a>> }

fn op(text: &str) -> (Op, usize) { match text { "==" => (Op::Eq, 0), "!=" => (Op::Ne, 0), "<" => (Op::Lt, 1), ">" => (Op::Gt, 1), "<=" => (Op::Le, 1), ">=" => (Op::Ge, 1), "+" => (Op::Add, 2), "-" => (Op::Sub, 2), "*" => (Op::Mul, 3), "/" => (Op::Div, 3), "%" => (Op::Rem, 3), _ => (Op::Eq, 9) } }

struct Parser<'a> { tokens: Vec<Token<'a>>, at: usize }
impl<'a> Parser<'a> {
    fn peek(&self) -> Token<'a> { self.tokens[self.at] }
    fn take(&mut self) -> Token<'a> { self.at += 1; self.tokens[self.at - 1] }
    fn accept(&mut self, text: &str) -> bool { let t = self.peek(); let yes = t.text == text && t.kind != Kind::Text; self.at += usize::from(yes); yes }
    fn expect(&mut self, text: &str) { if !self.accept(text) { panic!("line {}: expected {text}, got {}", self.peek().line, self.peek().text) } }
    fn program(&mut self) -> Vec<Stmt<'a>> { let mut list = Vec::new(); while self.peek().kind != Kind::End { list.push(self.statement()); } list }
    fn block(&mut self) -> Vec<Stmt<'a>> { self.expect("{"); let mut list = Vec::new(); while !self.accept("}") { list.push(self.statement()); } list }
    fn statement(&mut self) -> Stmt<'a> {
        if self.accept("let") { let name = self.take().text; self.expect("="); return Stmt::Let(name, self.ended()); }
        if self.accept("fn") {
            let (name, mut params) = (self.take().text, Vec::new());
            self.expect("(");
            while !self.accept(")") { params.push(self.take().text); self.accept(","); }
            return Stmt::Function(name, Function { params, body: self.block() });
        }
        if self.accept("if") { let test = self.expression(0); let then = self.block(); let other = if self.accept("else") { self.block() } else { Vec::new() }; return Stmt::If(test, then, other); }
        if self.accept("while") { let test = self.expression(0); return Stmt::While(test, self.block()); }
        if self.accept("return") { return Stmt::Return(self.ended()); }
        if self.peek().kind == Kind::Name && self.tokens[self.at + 1].text == "=" { let name = self.take().text; self.at += 1; return Stmt::Assign(name, self.ended()); }
        Stmt::Expression(self.ended())
    }
    fn ended(&mut self) -> Expr<'a> { let value = self.expression(0); self.expect(";"); value }
    fn expression(&mut self, level: usize) -> Expr<'a> {
        if level == 4 { return self.primary(); }
        let mut left = self.expression(level + 1);
        while self.peek().kind == Kind::Op {
            let (op, at) = op(self.peek().text);
            if at != level { break; }
            self.at += 1;
            left = Expr::Binary(op, Box::new((left, self.expression(level + 1))));
        }
        left
    }
    fn primary(&mut self) -> Expr<'a> {
        let token = self.take();
        match (token.kind, token.text) {
            (Kind::Number, text) => Expr::Literal(Value::Number(text.parse().unwrap())),
            (Kind::Text, text) => Expr::Literal(Value::Text(text.into())),
            (_, "true") => Expr::Literal(Value::Bool(true)),
            (_, "false") => Expr::Literal(Value::Bool(false)),
            (_, "(") => { let inner = self.expression(0); self.expect(")"); inner }
            (Kind::Name, name) => {
                if !self.accept("(") { return Expr::Variable(name); }
                let mut args = Vec::new();
                while !self.accept(")") { args.push(self.expression(0)); self.accept(","); }
                Expr::Call(name, args)
            }
            (_, text) => panic!("line {}: unexpected {text}", token.line),
        }
    }
}

struct Scope<'p, 'a> { values: RefCell<HashMap<&'a str, Value>>, parent: Option<&'p Scope<'p, 'a>> }
impl<'p, 'a> Scope<'p, 'a> {
    fn new(parent: Option<&'p Scope<'p, 'a>>) -> Self { Self { values: RefCell::default(), parent } }
    fn define(&self, name: &'a str, value: Value) { self.values.borrow_mut().insert(name, value); }
    fn get(&self, name: &str) -> Value { let mut scope = Some(self); while let Some(s) = scope { if let Some(v) = s.values.borrow().get(name) { return v.clone(); } scope = s.parent; } panic!("unknown name {name}") }
    fn set(&self, name: &str, value: Value) { let mut scope = Some(self); while let Some(s) = scope { if let Some(v) = s.values.borrow_mut().get_mut(name) { *v = value; return; } scope = s.parent; } panic!("unknown name {name}") }
}

#[derive(Default)]
struct Interpreter<'t, 'a> { functions: HashMap<&'a str, &'t Function<'a>>, output: Vec<String>, calls: u32 }
impl<'t, 'a> Interpreter<'t, 'a> {
    fn block(&mut self, list: &'t [Stmt<'a>], scope: &Scope<'_, 'a>, globals: &Scope<'_, 'a>) -> Option<Value> { list.iter().find_map(|s| self.statement(s, scope, globals)) }
    fn statement(&mut self, s: &'t Stmt<'a>, scope: &Scope<'_, 'a>, globals: &Scope<'_, 'a>) -> Option<Value> {
        match s {
            Stmt::Let(name, value) => { let v = self.evaluate(value, scope, globals); scope.define(name, v) }
            Stmt::Assign(name, value) => { let v = self.evaluate(value, scope, globals); scope.set(name, v) }
            Stmt::If(test, then, other) => { let list = if self.evaluate(test, scope, globals) == Value::Bool(true) { then } else { other }; return self.block(list, &Scope::new(Some(scope)), globals) }
            Stmt::While(test, body) => while self.evaluate(test, scope, globals) == Value::Bool(true) { let r = self.block(body, &Scope::new(Some(scope)), globals); if r.is_some() { return r; } },
            Stmt::Function(name, f) => { self.functions.insert(name, f); }
            Stmt::Return(value) => return Some(self.evaluate(value, scope, globals)),
            Stmt::Expression(value) => { self.evaluate(value, scope, globals); }
        }
        None
    }
    fn evaluate(&mut self, e: &'t Expr<'a>, scope: &Scope<'_, 'a>, globals: &Scope<'_, 'a>) -> Value {
        match e {
            Expr::Literal(v) => v.clone(),
            Expr::Variable(name) => scope.get(name),
            Expr::Binary(op, sides) => { let l = self.evaluate(&sides.0, scope, globals); let r = self.evaluate(&sides.1, scope, globals); binary(*op, l, r) }
            Expr::Call(name, args) => { let args: Vec<Value> = args.iter().map(|a| self.evaluate(a, scope, globals)).collect(); self.call(name, args, globals) }
        }
    }
    fn call(&mut self, name: &str, args: Vec<Value>, globals: &Scope<'_, 'a>) -> Value {
        self.calls += 1;
        if name == "print" { self.output.push(args.iter().map(Value::to_string).collect::<Vec<_>>().join(" ")); return Value::Null; }
        let f = *self.functions.get(name).unwrap_or_else(|| panic!("unknown function {name}"));
        let scope = Scope::new(Some(globals));
        let mut args = args.into_iter();
        for param in &f.params { scope.define(param, args.next().unwrap_or(Value::Null)); }
        self.block(&f.body, &scope, globals).unwrap_or(Value::Null)
    }
}
fn binary(op: Op, l: Value, r: Value) -> Value {
    match (op, &l, &r) {
        (Op::Eq, ..) => Value::Bool(l == r), (Op::Ne, ..) => Value::Bool(l != r),
        (_, Value::Number(a), Value::Number(b)) => match op {
            Op::Add => Value::Number(a + b), Op::Sub => Value::Number(a - b), Op::Mul => Value::Number(a * b), Op::Div => Value::Number(a / b), Op::Rem => Value::Number(a % b),
            Op::Lt => Value::Bool(a < b), Op::Gt => Value::Bool(a > b), Op::Le => Value::Bool(a <= b), _ => Value::Bool(a >= b) },
        (Op::Add, ..) => Value::Text(format!("{l}{r}").into()),
        _ => panic!("bad operands"),
    }
}
const SOURCE: &str = r#"
fn fib(n) { if n < 2 { return n; } return fib(n - 1) + fib(n - 2); }
fn gcd(a, b) { while b != 0 { let t = a % b; a = b; b = t; } return a; }
fn collatz(n) { let steps = 0; while n != 1 { if n % 2 == 0 { n = n / 2; } else { n = 3 * n + 1; } steps = steps + 1; } return steps; }
fn label(n) { if n % 15 == 0 { return "fizzbuzz"; } if n % 3 == 0 { return "fizz"; } if n % 5 == 0 { return "buzz"; } return "" + n; }
print("fib", fib(20));
let i = 1; let total = 0;
while i < 400 { total = total + gcd(i * 36, 360) + collatz(i); i = i + 1; }
print("total", total);
let line = ""; let k = 1;
while k <= 200 { line = line + label(k) + " "; k = k + 1; }
print(line);
"#;
fn main() {
    let statements: usize = (0..200).map(|_| Parser { tokens: lex(SOURCE), at: 0 }.program().len()).sum();
    println!("{statements}");
    let program = Parser { tokens: lex(SOURCE), at: 0 }.program();
    let (mut calls, mut last) = (0, String::new());
    for _ in 0..8 {
        let globals = Scope::new(None);
        let mut interpreter = Interpreter::default();
        interpreter.block(&program, &globals, &globals);
        calls += interpreter.calls;
        last = interpreter.output.join("|");
    }
    println!("{calls}\n{last}");
}
