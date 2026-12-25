type Run = (n: number) => number;
function twice(n: number): number { return n * 2; }
const a: { f: Run } = { f: (n) => n }; console.log(a); console.log([a]); console.log({ in: a });
const b: { f?: Run } = { f: twice }; console.log(b, [b]);
const c: Run[] = [twice, (n) => n]; console.log(c); console.log(twice);
const m = new Map<string, Run>([["t", twice]]); console.log(m);
class K { go = (n: number): number => n; x = 1; } console.log(new K(), [new K()]);
const d: { f: Run | string } = { f: "s" }; console.log(d);
const e: Run | string = twice as Run | string; console.log(e);
const u: unknown = twice; console.log(u, [u, 1]); const o: unknown = { f: twice, n: 1 }; console.log(o);
const named = Object.assign((n: number): number => n, { tag: "t" }); console.log(named);
const many: Record<string, Run> = { a: twice, b: (n) => n }; console.log(many);
console.log("%j %d %s", a, 1, "x"); console.log("%o", 1);
class Plain { hi(): string { return "hi"; } } console.log(new Plain()); const pl: unknown = new K(); console.log(pl);
console.log({ late: async () => 1 }.late.name, [() => 1].length);
{
  const a: { f?: Run | string } = { f: "s" }; console.log([a]);
  const b: { f: Map<string, number> | number[] } = { f: [1] }; console.log([b]);
  const c: { f: Record<string, number> | string } = { f: { x: 1 } }; console.log([c], c);
  const d: { f: Run | string } = { f: (n) => n }; console.log([d], d);
  const e: (Run | string)[] = ["a", (n) => n]; console.log(e);
}
