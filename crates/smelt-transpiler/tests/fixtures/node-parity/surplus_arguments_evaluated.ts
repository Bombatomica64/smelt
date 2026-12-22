// A call evaluates every argument, left to right, even the ones a callee
// without a rest parameter ignores.
let log: string[] = [];
function side(tag: string): number {
  log.push(tag);
  return log.length;
}
function seen(): string {
  const out = log.join(",");
  log = [];
  return out;
}

type NumFn = (...args: number[]) => number;
type AnyFn = (...args: any[]) => any;

// A local arrow narrower than its declared type.
const first: NumFn = (a) => a;
console.log(first(4, side("a")), seen());
const ordered: NumFn = (a, b) => a * 10 + b;
console.log(ordered(side("p"), side("q"), side("r")), seen());
const none: NumFn = () => 0;
console.log(none(side("only")), seen());

// Hoisted to a module function (erased parameters).
const pick: AnyFn = (a) => a;
console.log(pick(side("k"), side("d1"), side("d2")), seen());
const nothing: AnyFn = () => "none";
console.log(nothing(side("z")), seen());

// Self-referencing arrows are lifted to module functions.
const fact: NumFn = (n) => (n <= 1 ? 1 : n * fact(n - 1));
console.log(fact(4, side("f")), seen());
const idle: NumFn = () => (log.length > 99 ? idle() : 0);
console.log(idle(side("i")), seen());

// A spread whose elements pass the parameters.
const xs = [7, 8, 9];
console.log(first(...xs), first(side("s"), ...xs), seen());
function make(): number[] {
  side("make");
  return [5, 6];
}
console.log(first(...make()), seen());

// Not evaluated when the call is not.
const no = log.length > 100;
if (no) console.log(first(1, side("never")));
console.log(seen() === "");
console.log(no ? first(1, side("never")) : first(2, side("else")), seen());

// Near misses: a rest parameter keeps the surplus; literals have no effect.
const count: NumFn = (...all) => all.length;
console.log(count(1, side("rest")), seen());
console.log(first(3, 4, 5), seen());

// A dropped spread of a list runs nothing; a dropped generator spread runs
// the generator.
console.log(none(...xs), seen());
function* gen(): Generator<number> {
  side("gen");
  yield 1;
}
console.log(none(...gen()), seen());
