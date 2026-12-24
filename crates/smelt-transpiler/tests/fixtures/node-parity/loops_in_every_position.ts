// Loops in every branch position, and every way out of them. Each function
// returns what it traced, so a loop that restarts, stops early or skips code
// prints something else than Node.

let trace: string[] = [];
let ticks = 0;

function log(mark: string): void { trace.push(mark); }
/** A condition that calls: true twice out of three. */
function yes(): boolean { ticks++; return ticks % 3 !== 0; }
/** A condition that may throw. */
function risky(limit: number): boolean {
  ticks++;
  if (ticks % 5 === 0) throw new Error(`tick ${ticks}`);
  return ticks < limit;
}
function digit(c: string): boolean { return c >= "0" && c <= "9"; }
function letter(c: string): boolean { return (c >= "a" && c <= "z") || c === "_"; }

function show(name: string, run: () => string | number): void {
  trace = [];
  ticks = 0;
  let result: string;
  try { result = String(run()); } catch (e) { result = `threw ${(e as Error).message}`; }
  console.log(`${name}: ${result} [${trace.join(" ")}]`);
}

// A `while` with a compound condition in each arm of an `else if` chain.
function tokens(src: string): string {
  const out: string[] = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i];
    if (c === " ") i++;
    else if (digit(c)) {
      const start = i;
      while (i < src.length && digit(src[i])) i++;
      out.push(`n${src.slice(start, i)}`);
    } else if (letter(c)) {
      const start = i;
      while (i < src.length && letter(src[i])) i++;
      out.push(`w${src.slice(start, i)}`);
    } else if ("+-*/()".includes(c)) { out.push(c); i++; }
    else throw new Error(`unexpected ${c} at ${i}`);
  }
  return out.join(",");
}

// A loop as the `if`, `else if` and `else` arm, with code after each.
function arms(kind: number): number {
  let n = 0;
  if (kind === 0) {
    while (n < 5 && yes()) n++;
    log("if");
  } else if (kind === 1) {
    do { n += 2; } while (n < 9 && (yes() || n < 3));
    log("else-if");
  } else {
    for (let i = 0; i < 6 && !(i > 3 || !yes()); i++) n += 10;
    log("else");
  }
  log("after");
  return n;
}

// Conditions: `&&`, `||` and `!`, with calls on either side.
function conditions(): string {
  const counts: number[] = [];
  let n = 0;
  while (yes() && n < 9) n++;
  counts.push(n);
  while (n > 100 || yes()) n++;
  counts.push(n);
  while (!(n > 8 && !yes())) n++;
  counts.push(n);
  while ((n < 14 || yes()) && !(n % 7 === 6 && yes())) n++;
  counts.push(n);
  while (n < 20 && (yes() ? n % 2 === 0 || yes() : !yes())) n++;
  counts.push(n);
  // Nested operands without a call: each arm of a condition meets the next.
  while (n < 40 && (n % 2 === 0 || !(n % 5 === 4))) n++;
  counts.push(n);
  while ((n % 3 === 0 && !(n > 60)) || (n < 50 && (n % 4 !== 1 || n > 47))) n++;
  counts.push(n);
  return counts.join(",");
}

// `break` and `continue` out of one, two and three levels.
function labels(): string {
  const out: string[] = [];
  outer: for (let a = 0; a < 4; a++) {
    middle: for (let b = 0; b < 4; b++) {
      let c = 0;
      while (c < 4 && yes()) {
        c++;
        if (a === 1 && b === 1) continue outer;
        if (b === 2 && c === 1) continue middle;
        if (a === 3) break outer;
        if (c === 3) break;
        out.push(`${a}${b}${c}`);
      }
      if (b === 3 && yes()) break middle;
      out.push(`${a}${b}`);
    }
    out.push(`${a}`);
  }
  block: {
    if (out.length > 3) {
      do { if (yes()) break block; } while (true);
    }
    out.push("not here");
  }
  return out.join(" ");
}

// `return` and `throw` from the middle of nested loops.
function leave(how: number): string {
  let seen = 0;
  while (true) {
    for (const x of [1, 2, 3]) {
      seen += x;
      let j = 0;
      do {
        j++;
        if (how === 0 && seen > 6 && yes()) return `returned ${seen}`;
        if (how === 1 && seen > 9) throw new Error(`left at ${seen}`);
        if (how === 2 && seen > 7) break;
      } while (j < 2 && yes());
      if (how === 2 && seen > 7) break;
    }
    if (seen > 12) return `end ${seen}`;
    log(String(seen));
  }
}

// `switch` in loops: fall through, `continue` of the loop, a loop in a case.
function switches(): string {
  let text = "";
  scan: for (let i = 0; i < 12; i++) {
    switch (i % 6) {
      case 0:
        text += "a";
      case 1:
        text += "b";
        break;
      case 2: {
        let k = 0;
        while (k < 3 && yes()) { k++; if (k === 2) continue scan; }
        text += `k${k}`;
        break;
      }
      case 3:
        if (yes()) continue;
        text += "d";
        break;
      case 4:
        do { if (i > 6) break scan; } while (yes());
        break;
      default:
        text += "z";
    }
    text += ".";
  }
  return text;
}

// `try`, `catch` and `finally` in loops, and loops in each of the three.
function guarded(): string {
  const out: string[] = [];
  let rounds = 0;
  while (rounds < 6) {
    rounds++;
    try {
      while (risky(4 * rounds) && rounds < 5) out.push(`t${rounds}`);
      if (rounds === 2) continue;
      if (rounds === 5) break;
    } catch (e) {
      let k = 0;
      while (k < 2 && yes()) k++;
      out.push(`${(e as Error).message}/${k}`);
      if (k === 2) continue;
    } finally {
      let f = 0;
      do { f++; } while (f < 3 && yes());
      out.push(`f${f}`);
    }
    out.push(`r${rounds}`);
  }
  return out.join(" ");
}

function returnsThroughFinally(): string {
  for (let i = 0; ; i++) {
    try {
      let j = 0;
      while (j < 3 && yes()) { j++; if (i + j === 3) return `at ${i},${j}`; }
    } finally {
      log(`f${i}`);
    }
  }
}

// A body that starts with a branch, so its first block both begins the loop
// and decides something else.
function startsWithBranch(): number {
  let n = 0;
  do {
    if (n % 2 === 0) n += 3;
    else n += 2;
    if (n % 5 === 0) continue;
    n++;
  } while (n < 20 && !(n > 15 && yes()));
  return n;
}

// The test of a `do`/`while` runs after a `continue` too.
function continues(start: number): string {
  let rounds = 0;
  let value = start;
  outer: do {
    rounds++;
    switch (value % 4) {
      case 0: continue;
      case 1: break outer;
      case 2: value += 3; break;
      default: value++;
    }
    if (value > 6) continue outer;
    let inner = 0;
    do { if (inner === 1) continue; value++; } while (++inner < 2 && yes());
  } while (rounds < 3 && yes());
  return `${rounds} ${value}`;
}

// A loop whose body always returns, before code that has loops of its own.
function returnsFirst(n: number): number {
  let i = 0;
  while (i < 3 && (yes() || (n % 4 === 1 && yes()))) {
    i++;
    let inner = 0;
    while (inner < 2 && n % 2 === 1) { inner++; n += 3; }
    return n + 4;
  }
  try {
    for (let k = 0; k < 3 && n % 4 === 1; k++) {
      if (n % 2 === 1) { n += 5; break; } else if (yes()) n++;
    }
  } catch { n += 14; }
  return n;
}

// A `catch` block that ends the loop, and the block around it.
function fails(at: number): number { if (at > 2) throw new Error(`at ${at}`); return at; }
function caughtInLoop(start: number): number {
  let n = start;
  block: {
    try {
      let rounds = 0;
      do { rounds++; n++; } while (rounds < 2 && (fails(n) > 1 || n === 1));
    } catch (error) {
      n += (error as Error).message.length;
      break block;
    }
    n += 10;
  }
  return n + 100;
}

// Each operand of `(a && b) || c` runs at most once.
let calls = 0;
function text(length: number): string { calls++; return "x".repeat(length); }
function maybe(length: number): string | undefined { calls++; return length > 0 ? "y".repeat(length) : undefined; }
function odd(n: number): boolean { calls++; return n % 2 === 1; }
function operands(on: boolean): string {
  calls = 0;
  const flag = (on && odd(3)) || odd(2);
  const first = (on && text(2)) || "none";
  const second = (on && text(0)) || text(1);
  const third = (on && maybe(2)) || "none";
  let rounds = 0;
  while (rounds < 2 && ((on && odd(rounds)) || !odd(rounds))) rounds++;
  return [flag, first, second, third, rounds, calls].join(" ");
}

// The same shapes in a closure, a method and an async function.
const inClosure = (limit: number): number => {
  let n = 0;
  if (limit > 2) {
    while (n < limit && yes()) { n++; if (n === 4) return -n; }
  } else {
    do { n--; } while (n > -5 && (yes() || n === -3));
  }
  log("closure");
  return n;
};

class Reader {
  private at = 0;
  constructor(private readonly text: string) {}
  private more(): boolean { return this.at < this.text.length; }
  words(): string {
    const out: string[] = [];
    while (this.more()) {
      if (this.text[this.at] === ",") this.at++;
      else {
        const from = this.at;
        while (this.more() && this.text[this.at] !== ",") this.at++;
        out.push(this.text.slice(from, this.at));
      }
    }
    return out.join("|");
  }
}

// So does a getter, wherever the member read finds it.
class Counter {
  reads = 0;
  get next(): number { return this.reads++; }
  get label(): string { return `label ${++this.reads}`; }
  get #hidden(): string { return `hidden ${++this.reads}`; }
  hidden(on: boolean): string { return (on && this.#hidden) || "none"; }
}
class Inherits extends Counter {}
class Owner {
  counter = new Counter();
  reads = 0;
  get owned(): Counter { this.reads++; return this.counter; }
}
let statics = 0;
class Shared { static get label(): string { return `static ${++statics}`; } }
interface Labelled { label: string; reads: number }
const labelOf = (on: boolean, from: Labelled): string => (on && from.label) || "none";
const keyOf = (on: boolean, from: any, key: string): unknown => (on && from?.[key]) || "none";
function getters(on: boolean): string {
  const out: unknown[] = [];
  const own = new Counter();
  out.push((on && own.next) || "zero", own.reads, (on && own.label) || "none", own.reads);
  const inherits = new Inherits();
  out.push((on && inherits.label) || "none", inherits.reads);
  const behind = new Counter();
  out.push(labelOf(on, behind), behind.reads, behind.hidden(on), behind.reads);
  const owner = new Owner();
  out.push((on && owner.owned.label) || "none", owner.reads, owner.counter.reads);
  let reads = 0;
  const literal = { get label(): string { return `literal ${++reads}`; } };
  out.push((on && literal.label) || "none", reads);
  const erased: any = { get next() { return ++reads; } };
  out.push((on && erased.next) || "none", reads, keyOf(on, erased, "next"), reads);
  const proxy: any = new Proxy({} as any, { get: (_target: any, key: any) => `${String(key)} ${++reads}` });
  out.push((on && proxy.first) || "none", reads);
  statics = 0;
  out.push((on && Shared.label) || "none", statics);
  if ((on && own.next) || !on) out.push("then", own.reads); else out.push("else", own.reads);
  if ((on && erased.next) || !on) out.push("then", reads); else out.push("else", reads);
  return out.join(" ");
}

async function later(): Promise<boolean> { return yes(); }
async function inAsync(): Promise<string> {
  let n = 0;
  ticks = 0;
  for (let i = 0; i < 4; i++) {
    if (i % 2 === 0) {
      while (n < 9 && (await later())) n++;
    } else {
      do { n += 2; if (n > 7) return `async ${n}`; } while (await later());
    }
  }
  return `async end ${n}`;
}

show("tokens", () => tokens("12 + abc*(7 - x_y)/305"));
show("bad token", () => tokens("1 + ?"));
for (const kind of [0, 1, 2]) show(`arms ${kind}`, () => arms(kind));
show("conditions", conditions);
show("labels", labels);
for (const how of [0, 1, 2]) show(`leave ${how}`, () => leave(how));
show("switches", switches);
show("guarded", guarded);
show("finally", returnsThroughFinally);
show("branch first", startsWithBranch);
for (const start of [0, 1, 2, 3]) show(`continues ${start}`, () => continues(start));
for (const n of [0, 1, 2, 3, 4, 5]) show(`first ${n}`, () => returnsFirst(n));
for (const start of [0, 1, 5]) show(`caught ${start}`, () => caughtInLoop(start));
for (const on of [true, false]) show(`operands ${on}`, () => operands(on));
for (const on of [true, false]) show(`getters ${on}`, () => getters(on));
for (const limit of [1, 3, 9]) show(`closure ${limit}`, () => inClosure(limit));
show("method", () => new Reader("ab,,c,def").words());
inAsync().then((text) => console.log(text));
