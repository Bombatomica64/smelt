// A module constant holding a function another expression made.
type Op = (a: number, b: number) => number;
const ops: Record<string, Op> = { add: (a, b) => a + b, mul: (a, b) => a * b };
const adder = ops["add"]!;
const max = Math.max;
const parse = parseInt;
function compose(...fs: Array<(n: number) => number>): (n: number) => number {
  return (n) => fs.reduce((acc, f) => f(acc), n);
}
const pipeline = compose((n) => n + 1, (n) => n * 3);
class Counter {
  n = 0;
  next = (): number => ++this.n;
  static make(): () => number { const c = new Counter(); return () => c.next(); }
}
const tick = Counter.make();
const counter = new Counter();
const next = counter.next;
const memo = <A, R>(f: (a: A) => R): ((a: A) => R) => {
  const seen = new Map<A, R>();
  return (a) => { if (!seen.has(a)) seen.set(a, f(a)); return seen.get(a)!; };
};
let evaluations = 0;
const slow = memo((n: number): number => { evaluations += 1; return n * n; });
const maybe: Op | undefined = ops["sub"];
function all(): string {
  return [adder(1, 2), max(4, 9), parse("12px"), pipeline(2), tick(), tick(), next(), next(),
    slow(5), slow(5), evaluations, maybe?.(1, 2) ?? "none"].join(" ");
}
class Holder { read(): number { return pipeline(10) + tick(); } }
const arrow = (): number => slow(6) + adder(1, 1);
console.log(all());
console.log(new Holder().read(), arrow(), tick(), evaluations, counter.n);
const list = [3, 1, 2];
const mapped = (): string => list.map(pipeline).join();
console.log(mapped(), slow === slow, typeof pipeline);
export {};
