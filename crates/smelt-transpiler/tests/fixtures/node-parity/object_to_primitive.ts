// An object becomes a primitive through its own `[Symbol.toPrimitive]`,
// `toString` or `valueOf`, in the order the converting place asks for.
const log: string[] = [];

class Point {
  x: number;
  constructor(x: number) { this.x = x; }
  toString(): string { log.push("toString"); return `P(${this.x})`; }
}
class Sub extends Point {}
class Money {
  cents: number;
  constructor(cents: number) { this.cents = cents; }
  valueOf(): number { log.push("valueOf"); return this.cents; }
}
class Both {
  toString(): string { return "text"; }
  valueOf(): number { return 6; }
}
class Hinted {
  tag = "H";
  [Symbol.toPrimitive](hint: string): string { return this.tag + ":" + hint; }
}
class HintedSub extends Hinted {}
class Plain { a = 1; }
class Throws { toString(): string { throw new Error("no text"); } }
class NullText { toString(): string | null { return null; } }
class Loud extends Error { toString(): string { return "loud " + this.message; } }

interface Named { name: string; toString(): string }
interface Amount { valueOf(): number }
interface MaybeText { name: string; toString?: () => string }

const named: Named = { name: "x", toString() { return "named " + this.name; } };
const inherited: Named = { name: "y" };
const amount: Amount = { valueOf() { return 9; } };
const withText: MaybeText = { name: "m", toString: () => "maybe" };
const withoutText: MaybeText = { name: "m" };

const method = { n: 1, toString() { return "own" + this.n; } };
const arrow = { toString: () => "arrow" };
const valueOnly = { valueOf: () => 7 };
const both = { toString: () => "text", valueOf: () => "value" };
const symbol = { [Symbol.toPrimitive](hint: string) { return "sym-" + hint; } };
const plain = { a: 1 };
const counts: Record<string, () => string> = { a: () => "a" };

console.log("template");
console.log(`${new Point(1)} ${new Sub(2)} ${new Money(3)} ${new Both()} ${new HintedSub()} ${new Plain()}`);
console.log(`${named} ${inherited} ${amount} ${withText} ${withoutText}`);
console.log(`${method} ${arrow} ${valueOnly} ${both} ${symbol} ${plain} ${counts}`);
console.log(`${new NullText()} ${new Loud("bang")}`);

console.log("String");
console.log(String(new Point(1)), String(new Money(3)), String(new Both()), String(new Hinted()));
console.log(String(named), String(inherited), String(amount), String(arrow), String(symbol), String(both));
console.log(arrow.toString(), method.toString(), named.toString(), inherited.toString());

console.log("plus");
console.log("" + new Point(1), "" + new Money(3), "" + new Both(), "" + new Hinted(), "" + new Plain());
console.log(new Point(1) + "|", new Money(3) + "|", new Both() + "|", new HintedSub() + "|");
console.log("" + named, "" + inherited, "" + amount, "" + withText, "" + withoutText);
console.log("" + method, "" + arrow, "" + valueOnly, "" + both, "" + symbol, "" + plain);
let text = ">";
text += new Money(4);
text += arrow;
text += both;
console.log(text);

console.log("arrays");
const mixed: (Point | string)[] = [new Point(7), "s"];
console.log(mixed.join(), `${mixed}`);
console.log([new Point(1), new Sub(2)].join("|"), [new Money(1)].join(), [new Both()].join());
console.log([named, inherited].join("|"), [arrow, arrow].join("|"), [symbol].join());
console.log(`${[new Point(1), new Point(2)]}`, String([named]), "" + [new Both()], [new Hinted()].toString());
console.log(`${[[new Point(1)], [new Point(2), new Point(3)]]}`, [[named], []].join(";"));
const sparse: (Point | null)[] = [new Point(1), null, new Point(3)];
console.log(`${sparse}`, sparse.join("-"));
const pair: [Point, Both] = [new Point(5), new Both()];
console.log(`${pair}`);

console.log("absent");
function maybe<T>(value: T, present: boolean): T | null { return present ? value : null; }
const some = maybe(new Money(8), log.length > 0);
const none = maybe(new Money(8), log.length < 0);
console.log(`${some} ${none}`, "" + some, "" + none, String(maybe(named, true)), String(maybe(named, false)));

const either: (Point | null | undefined)[] = [new Point(1), null, undefined];
for (const point of either) console.log(`${point}`, "" + point, String(point));
console.log(either.join("|"), `${either}`);
const lookup = new Map<string, Money>([["a", new Money(12)]]);
console.log(`${lookup.get("a")} ${lookup.get("b")}`, "" + lookup.get("a"), "" + lookup.get("b"), Number(lookup.get("a")));

console.log("erased");
const erased: unknown[] = [
  new Point(1), new Sub(2), new Money(3), new Both(), new HintedSub(), new Plain(),
  named, inherited, amount, method, arrow, valueOnly, both, symbol, plain, null, undefined, 4, "s", true, [1, [2]],
];
for (const value of erased) console.log(`${value}`, String(value), "" + (value as any), (value as any) + "!");
console.log(erased.join("|"));
console.log((valueOnly as any) + 1, (new Money(5) as any) + (new Money(6) as any), (both as any) + (valueOnly as any));

console.log("keys");
const table: Record<string, number> = {};
table[method as any] = 1;
table[new Point(1) as any] = 2;
table[new Money(1) as any] = 3;
table[symbol as any] = 4;
table[arrow as any] = 5;
console.log(Object.keys(table).join());

console.log("numbers");
console.log(Number(new Money(5)), +new Money(6), Number(amount), Number(valueOnly), Number(new Both()), Number(new Plain()));
console.log(new Money(5) < new Money(6), new Money(5) >= new Money(6), amount > amount, new Point(1) < new Point(2));
console.log((new Money(5) as any) * 2, (valueOnly as any) - 1, (erased[2] as any) < (erased[8] as any), +(erased[11] as any));

console.log(-new Money(5), ~new Money(5), (new Money(9) as any) & 3, -(valueOnly as any), ~(valueOnly as any), -(plain as any));
function before(value: any, text: string): string { return `${value < text} ${text >= value}`; }
function ordered<T>(left: T, right: T): boolean { return left < right; }
console.log(before("a", "b"), before(3, "4"), before(3, "x"), before(new Money(3), "4"), before(both, "7"), before(arrow, "b"));
console.log(ordered(1, 2), ordered("b", "a"), ordered(new Money(1), new Money(2)), ordered<unknown>(arrow, "b"), ordered<unknown>(valueOnly, 8));

console.log("errors");
function attempt(label: string, run: () => string): void {
  try { console.log(label, run()); } catch (error) { console.log(label, String(error)); }
}
attempt("throws", () => `${new Throws()}`);
attempt("erased throws", () => `${new Throws() as unknown}`);
attempt("no primitive", () => String({ toString: () => ({}), valueOf: () => ({}) } as unknown));
attempt("text is an object", () => String({ toString: () => ({}), valueOf: () => 3 } as unknown));

console.log("order");
log.length = 0;
function step(name: string): string { log.push(name); return name; }
const joined = new Point(1) + step("right") + new Money(2) + step("end");
console.log(joined, log.join());
log.length = 0;
console.log(`${new Point(1)}${step("middle")}${new Money(2)}`, log.join());
log.length = 0;
console.log((new Money(1) as any) + (step("dynamic") as any), log.join());

// A conversion that writes: a read ahead of it keeps its value, one after it
// sees the write, and both operands are read before either converts.
let turns = 0;
class Turn {
  seen = 0;
  mark = 0;
  valueOf(): number { turns += 1; this.seen += 1; return this.seen * 10; }
  toString(): string { turns += 100; this.mark += 1; return `t${this.mark}`; }
}
function writes(turn: Turn, any: any): string {
  const ahead = turn.seen + any;
  const after = any + turn.seen;
  const minus = turn.seen - any * turn.seen;
  return `${turns} ${any} ${turns} ${turn.mark}|${ahead} ${after} ${minus}|${any < turn.seen} ${turn.seen}`;
}
const turn = new Turn();
console.log(writes(turn, turn), turns, [turns, String(turn as unknown), turns].join());
console.log(turns + (turn as any), (turn as any) + turns, turns, turn.mark + `${turn as unknown}` + turn.mark);
function textOf<T>(items: T[], at: number): string { const item = items[at]; return "" + item + `|${item}`; }
function lessOne<T>(items: T[], at: number): number { const item = items[at] as any; return item - 1; }
// The object converted is read from storage its own conversion writes.
class Shelf {
  held: unknown = this.make("a");
  list: unknown[] = [this.make("b")];
  writes = 0;
  make(name: string): unknown {
    return { valueOf: () => { this.writes += 1; this.held = this.writes; this.list = [name]; return this.writes; } };
  }
  read(): string {
    const first = (this.held as any) - 1;
    this.held = this.make("c");
    const second = (this.held as any) < (this.list[0] as any);
    this.held = this.make("d");
    const third = "" + this.held;
    this.held = this.make("e");
    const fourth = (this.held as any) + (this.held as any);
    this.held = this.make("f");
    return `${first} ${second} ${third} ${fourth} ${Number(this.held)} ${this.writes} ${this.list}`;
  }
}
console.log(new Shelf().read());
// A record of functions beside an operand only the program knows.
const counted: Record<string, () => number> = { valueOf: () => 40 };
console.log((turns as any) + (counted as any), (counted as any) + 1, 1 + (counted as any), "" + (counted as any));
console.log(textOf([turn], 0), textOf([turn], 1), textOf(["a"], 0), textOf<string>([], 0), lessOne([turn], 0), lessOne<number>([], 0));

// A base-typed value converts through the class it really is.
class Base {
  toString(): string { return "base"; }
  describe(): string { return `<${this}>`; }
}
class Override extends Base { toString(): string { return "override"; } }
class Middle extends Base { size = 1; }
class Lowest extends Middle { toString(): string { return "lowest"; } }
abstract class Shape {
  abstract toString(): string;
  abstract valueOf(): number;
  describe(): string { return `[${this}]` + Number(this); }
}
class Square extends Shape {
  toString(): string { return "square"; }
  valueOf(): number { return 4; }
}
const base: Base = new Base();
const override: Base = new Override();
const middle: Middle = new Lowest();
const shape: Shape = new Square();
console.log("dispatch");
console.log(`${base} ${override} ${middle} ${shape}`, String(override), override + "", shape + "");
console.log(base.describe(), override.describe(), middle.describe(), shape.describe());
console.log([base, override].join(), [shape].join(), +shape, Number(shape));

const failures: unknown[] = [new Loud("one"), new TypeError("two"), new Error(""), [new Loud("three"), new RangeError("four")]];
console.log("erased errors");
for (const failure of failures) console.log(`${failure}`, "" + failure, String(failure));
console.log(failures.join("; "));

// `-` and `~` read the number of an object that converts itself as text too.
class Digits {
  toString(): string {
    return "10";
  }
}
const digits = new Digits();
const cash = new Money(8);
console.log(-digits, ~digits, +digits, -cash, ~cash);
