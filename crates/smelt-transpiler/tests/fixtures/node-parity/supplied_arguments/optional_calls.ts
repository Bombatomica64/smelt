function count(a?: number, b?: string): number { return arguments.length; }
type F = (a?: number, b?: string) => number;
const m = new Map<string, F>([["c", count]]);
console.log(m.get("c")?.(), m.get("c")!(1), m.get("c")!(), m.get("d")?.());
const f = m.get("c");
console.log(f?.(), f?.(1), f?.(1, "a"));
if (f) console.log(f(), f(1));
interface H { run?: F }
const h: H = { run: count };
console.log(h.run?.(), h.run?.(2), h.run!());
const n: { h?: H } = { h };
console.log(n.h?.run?.(), n.h?.run?.(3));
const xs: (F | undefined)[] = [count, undefined];
console.log(xs[0]?.(), xs[1]?.(), xs.map((x) => x?.()).join());
export {};
