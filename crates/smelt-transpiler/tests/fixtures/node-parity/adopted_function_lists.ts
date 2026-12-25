// Lists of functions in a program that adopts the containers of untyped arguments.
type Opts = { phase: number; tag: string };
type Hook = (opts: Opts) => string | undefined;
class Rows { seen: number[][] = [];
  add(rows: number[][]): number { rows.push([9]); this.seen = rows; return rows.length; }
}
interface Bag { hooks: Hook[]; label: string }
class Runner { last: Bag | null = null; run(b: Bag): string { b.label = "set"; this.last = b; return b.label + b.hooks.length + b.hooks[0]!({ phase: 1, tag: "k" }); } }
const hooks = (value: unknown): number => { const list = (value as { hooks?: Hook[] }).hooks; if (!list) return -1; list.forEach((h) => { const r = h({ phase: 1, tag: "t" }); console.log(r === undefined); }); return list.length; };
const r: any = new Rows(); const raw: any = JSON.parse("[[1],[2]]"); console.log(r.add(raw), raw.length, raw[2][0]);
console.log(hooks({ hooks: [(o: { tag: string }) => (o.tag === "t" ? undefined : "x")] }), hooks({}));
const u: any = new Runner(); const bag: any = { hooks: [(o: Opts) => o.tag], label: "x" }; console.log(u.run(bag)); console.log(bag.hooks.length, bag.label);
const fns: ((x: number) => number)[] = [(x) => x + 1]; const all: unknown[] = fns as unknown[]; all.push((x: number) => x * 3); console.log(fns.length, fns[1]!(5));
class Steps { add(fs: ((x: number) => number)[]): number { fs.push((x) => x - 1); return fs.length; } }
const st: any = new Steps(); const steps: any = [(x: number) => x]; console.log(st.add(steps), steps.length, steps[1](5));
