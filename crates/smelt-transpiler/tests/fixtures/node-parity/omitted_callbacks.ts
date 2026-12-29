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
// The same where the callee also writes a list of the caller.
class Sink {
  static fill<T>(from: T[], into: T[], read?: (v: T) => T): T[] {
    for (const v of from) into.push(read ? read(v) : v);
    return into;
  }
  fill<T>(from: T[], into: T[], read?: (v: T) => T): T[] {
    for (const v of from) into.push(read ? read(v) : v);
    return into;
  }
}
function fill<T>(from: T[], into: T[], read?: (v: T) => T): T[] {
  if (read === undefined) return [from[0]!];
  const out: T = read(from[0]!);
  into.push(out);
  return [out];
}
function fillAll<T>(from: T[], into: T[], reads: ((v: T, at: number) => T)[]): number {
  reads.forEach((read, at) => into.push(read(from[at]!, at)));
  return into.length;
}
function forwarded(read: (v: number) => number, maybe?: (v: number) => number): string {
  const into: number[] = [];
  const back = [fill([1, 2], into, read), fill([3], into, maybe), fill([4], into)];
  Sink.fill([5], into, read);
  Sink.fill([6], into, maybe);
  new Sink().fill([7], into, read);
  const size = fillAll([8, 9], into, [read, (v, at) => v + at]);
  return JSON.stringify([back, into, size]);
}
console.log(forwarded((v) => v * 10), forwarded((v) => v + 1, (v) => -v));
const upper = (p: Point): Point => ({ x: p.x, s: p.s.toUpperCase() });
const kept: Point[] = [];
console.log(fill(ps, kept, upper), fill(words, ["z"], (w) => w + w), Sink.fill(ps, kept, upper).length, kept);
export {};
