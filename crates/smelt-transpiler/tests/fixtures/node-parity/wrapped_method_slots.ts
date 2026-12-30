// What a method decorator does by hand: wrap a method, and call the wrapper on the instance.
interface Ctx<This, F> { kind: "method"; name: string; access: { get(o: This): F } }
const seen: string[] = [];
function traced<This, Args extends unknown[], R>(
  value: (this: This, ...args: Args) => R, c: Ctx<This, (this: This, ...args: Args) => R>,
): (this: This, ...args: Args) => R {
  seen.push(c.name);
  let calls = 0;
  return function (this: This, ...args: Args): R { calls += 1; seen.push(`${c.name}${calls}`); return value.call(this, ...args); };
}
class Counter {
  base = 20;
  static slot: (this: Counter, by: number, tag: string) => string;
  static { Counter.slot = traced(Counter.prototype.original, { kind: "method", name: "run", access: { get: (o) => o.run } }); }
  original(by: number, tag: string): string { return tag + (this.base + by); }
  run(by: number, tag: string): string { return Counter.slot.call(this, by, tag); }
}
const c = new Counter(); c.run(1, "a");
console.log(c.run(2, "b"), seen.join());
export {};
