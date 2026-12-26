// A fallback of another type parameter keeps its own value: `x ?? d` over
// `T` and `D` is a `T | D`, whichever absence `x` holds.
function orElse<T, D>(x: T | null | undefined, d: D): T | D { return x ?? d; }
function orWhenMissing<T, D>(x: T | undefined, d: D): T | D { return x ?? d; }
function orWhenNull<T, D>(x: T | null, d: D): T | D { return x ?? d; }
function either<T, D>(x: T | undefined, y: T | null, d: D): T | D { return x ?? y ?? d; }
function kept<T, D>(x: T | null | undefined, d: D): string {
  const found = x ?? d;
  return String(found);
}
function same<T>(x: T | null | undefined, d: T): T { return x ?? d; }
function bounded<T, D extends T>(x: T | null | undefined, d: D): T { return x ?? d; }
class Cell<T> {
  private readonly held: T | null;
  constructor(held: T | null) { this.held = held; }
  or<D>(d: D): T | D { return this.held ?? d; }
}
const missing: string | undefined = [1].length > 1 ? "x" : undefined;
console.log(orElse(null, "d"), orElse<number, string>(null, "d"), orElse<number, string>(undefined, "d"));
console.log(orElse<number, string>(3, "d"), orElse<number, string>(0, "d"), orElse(missing, 5));
console.log(orElse(missing, ["l"]), orElse<number, null>(undefined, null), orElse<number, undefined>(null, undefined));
console.log(orWhenMissing(missing, 7), orWhenMissing("a", 7), orWhenNull<string, number>(null, 8), orWhenNull("b", 8));
console.log(either<string, number>(undefined, null, 1), either<string, number>(undefined, "y", 1));
console.log(kept<number, string>(null, "kept"), kept(4, "kept"));
console.log(same<string>(null, "s"), same(undefined, 2), bounded<string | number, string>(null, "b"));
console.log(new Cell<number>(null).or("cell"), new Cell(6).or("cell"));
const fallback = { n: 1 };
const got = orElse<string, { n: number }>(null, fallback);
fallback.n = 2;
console.log(got === fallback, typeof got === "object" ? got.n : got);
