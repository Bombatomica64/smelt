// Callbacks a call may leave out, or passes in a list, given to each kind of
// generic callee: a static method, a method, a constructor and a function.
type Point = { x: number; s: string };
const words = ["b", "a", "cc"];
const ps: Point[] = [{ x: 1, s: "q" }, { x: 2, s: "r" }];

class Util {
  static first<T>(xs: T[], test: (v: T) => boolean = () => true): T | undefined {
    return xs.find(test);
  }
  static mapped<T, R>(xs: T[], read?: (v: T, at: number) => R): (R | undefined)[] {
    return xs.map((x, at) => read?.(x, at));
  }
  static passes<T>(x: T, tests: ((v: T) => boolean)[]): boolean {
    return tests.every((test) => test(x));
  }
  static kept<T>(test: (v: T) => boolean): (v: T) => boolean {
    return (v) => !test(v);
  }
  static either<T>(x: T, fallback?: T): T[] {
    return fallback === undefined ? [x] : [x, fallback];
  }
  first<T>(xs: T[], test: (v: T) => boolean = () => true): T | undefined {
    return xs.find(test);
  }
}
class Shelf<T> {
  static of<U>(xs: U[], test?: (v: U) => boolean): Shelf<U> {
    return new Shelf(xs, test);
  }
  readonly xs: T[];
  readonly test?: (v: T) => boolean;
  constructor(xs: T[], test?: (v: T) => boolean) {
    this.xs = xs;
    this.test = test;
  }
  picked(): T[] {
    return this.test ? this.xs.filter(this.test) : this.xs;
  }
}
function first<T>(xs: T[], test: (v: T) => boolean = () => true): T | undefined {
  return xs.find(test);
}
const long = (t: string): boolean => t.length > 1;

console.log(Util.first(words), Util.first(words, long), Util.first(ps), Util.first(ps, (p) => p.x > 1));
console.log(Util.mapped(words, (w, at) => w + at), Util.mapped(ps, (p) => p.x), Util.mapped([1, 2]));
console.log(Util.passes("abc", [long, (t) => t.startsWith("a")]), Util.passes(ps[0]!, [(p) => p.x > 1]));
console.log(Util.kept(long)("a"), Util.kept((p: Point) => p.x > 1)(ps[1]!));
console.log(Util.either(1), Util.either("a", "b"), Util.either(ps[0]!).length);
console.log(new Util().first(words), new Util().first(ps, (p) => p.x > 1), first(words), first(ps, (p) => p.x > 1));
console.log(new Shelf(words).picked(), new Shelf(ps, (p) => p.x > 1).picked());
console.log(Shelf.of(words).picked(), Shelf.of(words, long).picked(), Shelf.of(ps, (p) => p.x < 2).picked());
export {};
