class Ctx {
  json<T>(value: T, code?: number): string { return `${JSON.stringify(value)} ${code ?? "-"}`; }
  all<T>(...values: T[]): string { return `${values.length} ${JSON.stringify(values)}`; }
  maybe<T>(first: string, value?: T): string { return `${first} ${value === undefined ? "none" : JSON.stringify(value)}`; }
  each<T>(values: T[], more: T): string { return `${values.length} ${JSON.stringify(more)}`; }
}
class Box<V> {
  held: V;
  constructor(held: V) { this.held = held; }
  swap(next: V, spare?: V): V { const old = this.held; this.held = spare === undefined ? next : spare; return old; }
  fill(...values: V[]): number { for (const value of values) this.held = value; return values.length; }
}
function call(f: unknown, ...args: unknown[]): unknown { return (f as (...all: unknown[]) => unknown)(...args); }
const ctx = new Ctx();
console.log(call(ctx.json, 1), call(ctx.json, "a", 2), call(ctx.json, null));
console.log(call(ctx.all, 1, "b"), call(ctx.all));
console.log(call(ctx.maybe, "x"), call(ctx.maybe, "x", 4));
console.log(call(ctx.each, [1, 2], 3));
const box = new Box<number | string>(1);
console.log(call(box.swap.bind(box), "two"), box.held, call(box.swap.bind(box), 3, "four"), box.held);
console.log(call(box.fill.bind(box), 5, "six"), box.held);
const show = <T>(first: T, ...rest: T[]): string => `${JSON.stringify(first)} ${rest.length}`;
console.log(call(show, 1, 2, 3), call(show, "q"));
