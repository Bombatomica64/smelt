// A class of the program with the name of one of the language, and one that extends it.
class RangeError { message: number; constructor(at: number) { this.message = at; } }
const range = new RangeError(4);
console.log(range.message + 1, `<${range.message}>`, range instanceof RangeError);
class Failure extends Error {}
function kind(maybe: Error | null | undefined): string { return maybe === undefined ? "undefined" : maybe === null ? "null" : maybe.message + (maybe instanceof Failure); }
console.log(kind(new Failure("f")), kind(null), kind(undefined), kind(new TypeError("t")));
// A list a closure changes, in a program that reads a name of unknown origin.
function cuts(xs: number[]): number {
  const cut = (): number => { xs.pop(); return xs.length; };
  return cut() + cut();
}
console.log(cuts([1, 2, 3]));
try { throw new TypeError("no list"); } catch (e) { console.log((e as Error).name); }
// Two errors of one text are two errors, and an error that is not there reads as absent.
function same(a: Error, b: Error): boolean { return a === b; }
const twin = new Error("t"), other = new Error("t");
console.log(same(twin, twin), same(twin, other), [other].includes(twin), [other, twin].indexOf(twin), new Set([twin, other, twin]).size);
function text(e: Error): string { return e?.message ?? "absent"; }
const nothing: any = JSON.parse("{}").error;
console.log(text(nothing), text(twin));
class SyntaxError { message: number; constructor(at: number) { this.message = at; } }
function where(s: SyntaxError): string { const at = s.message; return `${at}:${s.message}`; }
const odd: any = { message: 5 };
console.log(where(new SyntaxError(2)), where(odd), where(odd as SyntaxError), (odd as SyntaxError).message + 1);
class Spot { at: number; constructor(at: number) { this.at = at; } toString(): string { return `spot ${this.at}`; } }
class EvalError { message: Spot; constructor(at: number) { this.message = new Spot(at); } }
const evil = new EvalError(3), loose: any = evil;
console.log(`<${evil.message}>`, evil.message + "!");
loose.message = "text";
console.log(loose.message);
