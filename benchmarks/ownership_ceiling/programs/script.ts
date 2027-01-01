// A small script language: lexer, recursive descent parser, tree-walking interpreter with nested scopes.
type TokenKind = 'number' | 'string' | 'name' | 'keyword' | 'op' | 'end';
interface Token { kind: TokenKind; text: string; line: number }

const KEYWORDS = new Set(['let', 'fn', 'if', 'else', 'while', 'return', 'true', 'false']);

class Lexer {
  private at = 0;
  private line = 1;
  constructor(private readonly source: string) {}
  all(): Token[] {
    const tokens: Token[] = [];
    while (true) {
      const token = this.next();
      tokens.push(token);
      if (token.kind === 'end') return tokens;
    }
  }
  private next(): Token {
    const { source } = this;
    while (this.at < source.length) {
      const c = source[this.at]!;
      if (c === '\n') this.line++;
      else if (c !== ' ' && c !== '\t') break;
      this.at++;
    }
    if (this.at >= source.length) return { kind: 'end', text: '', line: this.line };
    const start = this.at;
    const c = source[this.at]!;
    if (c >= '0' && c <= '9') {
      while (this.at < source.length && source[this.at]! >= '0' && source[this.at]! <= '9') this.at++;
      return { kind: 'number', text: source.slice(start, this.at), line: this.line };
    }
    if (isLetter(c)) {
      while (this.at < source.length && isLetter(source[this.at]!)) this.at++;
      const text = source.slice(start, this.at);
      return { kind: KEYWORDS.has(text) ? 'keyword' : 'name', text, line: this.line };
    }
    if (c === '"') {
      this.at++;
      while (source[this.at] !== '"') this.at++;
      this.at++;
      return { kind: 'string', text: source.slice(start + 1, this.at - 1), line: this.line };
    }
    const two = source.slice(this.at, this.at + 2);
    if (two === '==' || two === '!=' || two === '<=' || two === '>=') {
      this.at += 2;
      return { kind: 'op', text: two, line: this.line };
    }
    this.at++;
    return { kind: 'op', text: c, line: this.line };
  }
}

function isLetter(c: string): boolean {
  return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c === '_';
}

type Expr =
  | { type: 'literal'; value: Value }
  | { type: 'variable'; name: string }
  | { type: 'binary'; op: string; left: Expr; right: Expr }
  | { type: 'call'; callee: string; args: Expr[] };
type Stmt =
  | { type: 'let'; name: string; value: Expr }
  | { type: 'assign'; name: string; value: Expr }
  | { type: 'if'; test: Expr; then: Stmt[]; otherwise: Stmt[] }
  | { type: 'while'; test: Expr; body: Stmt[] }
  | { type: 'function'; name: string; fn: FunctionDef }
  | { type: 'return'; value: Expr }
  | { type: 'expression'; value: Expr };
interface FunctionDef { name: string; params: string[]; body: Stmt[] }
type Value = number | string | boolean | null;

const LEVELS: string[][] = [['==', '!='], ['<', '>', '<=', '>='], ['+', '-'], ['*', '/', '%']];

class Parser {
  private at = 0;
  constructor(private readonly tokens: Token[]) {}
  private peek(): Token { return this.tokens[this.at]!; }
  private take(): Token { return this.tokens[this.at++]!; }
  private is(text: string): boolean { const t = this.peek(); return t.text === text && t.kind !== 'string'; }
  private accept(text: string): boolean {
    if (!this.is(text)) return false;
    this.at++;
    return true;
  }
  private expect(text: string): void {
    if (!this.accept(text)) throw new Error(`line ${this.peek().line}: expected ${text}, got ${this.peek().text}`);
  }
  program(): Stmt[] {
    const list: Stmt[] = [];
    while (this.peek().kind !== 'end') list.push(this.statement());
    return list;
  }
  private block(): Stmt[] {
    const list: Stmt[] = [];
    this.expect('{');
    while (!this.accept('}')) list.push(this.statement());
    return list;
  }
  private statement(): Stmt {
    if (this.accept('let')) {
      const name = this.take().text;
      this.expect('=');
      return { type: 'let', name, value: this.ended() };
    }
    if (this.accept('fn')) {
      const name = this.take().text;
      const params: string[] = [];
      this.expect('(');
      while (!this.accept(')')) {
        params.push(this.take().text);
        this.accept(',');
      }
      return { type: 'function', name, fn: { name, params, body: this.block() } };
    }
    if (this.accept('if')) {
      const test = this.expression(0);
      const then = this.block();
      return { type: 'if', test, then, otherwise: this.accept('else') ? this.block() : [] };
    }
    if (this.accept('while')) {
      const test = this.expression(0);
      return { type: 'while', test, body: this.block() };
    }
    if (this.accept('return')) return { type: 'return', value: this.ended() };
    if (this.peek().kind === 'name' && this.tokens[this.at + 1]!.text === '=') {
      const name = this.take().text;
      this.at++;
      return { type: 'assign', name, value: this.ended() };
    }
    return { type: 'expression', value: this.ended() };
  }
  private ended(): Expr {
    const value = this.expression(0);
    this.expect(';');
    return value;
  }
  private expression(level: number): Expr {
    if (level === LEVELS.length) return this.primary();
    let left = this.expression(level + 1);
    while (this.peek().kind === 'op' && LEVELS[level]!.includes(this.peek().text)) {
      const op = this.take().text;
      left = { type: 'binary', op, left, right: this.expression(level + 1) };
    }
    return left;
  }
  private primary(): Expr {
    const token = this.take();
    if (token.kind === 'number') return { type: 'literal', value: Number(token.text) };
    if (token.kind === 'string') return { type: 'literal', value: token.text };
    if (token.text === 'true' || token.text === 'false') return { type: 'literal', value: token.text === 'true' };
    if (token.text === '(') {
      const inner = this.expression(0);
      this.expect(')');
      return inner;
    }
    if (token.kind !== 'name') throw new Error(`line ${token.line}: unexpected ${token.text}`);
    if (!this.accept('(')) return { type: 'variable', name: token.text };
    const args: Expr[] = [];
    while (!this.accept(')')) {
      args.push(this.expression(0));
      this.accept(',');
    }
    return { type: 'call', callee: token.text, args };
  }
}

class Scope {
  private readonly values = new Map<string, Value>();
  constructor(private readonly parent: Scope | null) {}
  define(name: string, value: Value): void { this.values.set(name, value); }
  get(name: string): Value {
    let scope: Scope | null = this;
    while (scope !== null) {
      const value = scope.values.get(name);
      if (value !== undefined) return value;
      scope = scope.parent;
    }
    throw new Error(`unknown name ${name}`);
  }
  set(name: string, value: Value): void {
    let scope: Scope | null = this;
    while (scope !== null) {
      if (scope.values.has(name)) {
        scope.values.set(name, value);
        return;
      }
      scope = scope.parent;
    }
    throw new Error(`unknown name ${name}`);
  }
}

class Interpreter {
  private readonly functions = new Map<string, FunctionDef>();
  private readonly globals = new Scope(null);
  readonly output: string[] = [];
  private returned: Value | undefined = undefined;
  calls = 0;

  run(program: Stmt[]): void { this.block(program, this.globals); }

  private block(list: Stmt[], scope: Scope): void {
    for (const statement of list) {
      this.statement(statement, scope);
      if (this.returned !== undefined) return;
    }
  }

  private statement(s: Stmt, scope: Scope): void {
    switch (s.type) {
      case 'let': scope.define(s.name, this.evaluate(s.value, scope)); break;
      case 'assign': scope.set(s.name, this.evaluate(s.value, scope)); break;
      case 'if': this.block(this.evaluate(s.test, scope) === true ? s.then : s.otherwise, new Scope(scope)); break;
      case 'while':
        while (this.evaluate(s.test, scope) === true) {
          this.block(s.body, new Scope(scope));
          if (this.returned !== undefined) return;
        }
        break;
      case 'function': this.functions.set(s.name, s.fn); break;
      case 'return': this.returned = this.evaluate(s.value, scope); break;
      case 'expression': this.evaluate(s.value, scope); break;
    }
  }

  private evaluate(e: Expr, scope: Scope): Value {
    switch (e.type) {
      case 'literal': return e.value;
      case 'variable': return scope.get(e.name);
      case 'binary': return binary(e.op, this.evaluate(e.left, scope), this.evaluate(e.right, scope));
      case 'call': return this.call(e.callee, e.args.map((arg) => this.evaluate(arg, scope)));
    }
  }

  private call(name: string, args: Value[]): Value {
    this.calls++;
    if (name === 'print') {
      this.output.push(args.map((arg) => String(arg)).join(' '));
      return null;
    }
    const fn = this.functions.get(name);
    if (fn === undefined) throw new Error(`unknown function ${name}`);
    const scope = new Scope(this.globals);
    fn.params.forEach((param, i) => scope.define(param, args[i] ?? null));
    this.block(fn.body, scope);
    const result = this.returned;
    this.returned = undefined;
    return result ?? null;
  }
}

function binary(op: string, left: Value, right: Value): Value {
  if (op === '==') return left === right;
  if (op === '!=') return left !== right;
  if (typeof left === 'number' && typeof right === 'number') {
    switch (op) {
      case '+': return left + right;
      case '-': return left - right;
      case '*': return left * right;
      case '/': return left / right;
      case '%': return left % right;
      case '<': return left < right;
      case '>': return left > right;
      case '<=': return left <= right;
      case '>=': return left >= right;
    }
  }
  if (op === '+') return String(left) + String(right);
  throw new Error(`bad operands for ${op}`);
}

const SOURCE = `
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
`;

let statements = 0;
for (let round = 0; round < 200; round++) statements += new Parser(new Lexer(SOURCE).all()).program().length;
console.log(statements);
const program = new Parser(new Lexer(SOURCE).all()).program();
let calls = 0;
let last = '';
for (let round = 0; round < 8; round++) {
  const interpreter = new Interpreter();
  interpreter.run(program);
  calls += interpreter.calls;
  last = interpreter.output.join('|');
}
console.log(calls);
console.log(last);
