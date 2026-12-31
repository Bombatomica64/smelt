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
