// An element that is there keeps its fallback from running, also a 0 or an empty
// text; one that is missing lets it run, whatever the elements are.
const typed: Record<string, number> = { t: 0, u: 3 };
const xs: number[] = [1, 2];
const ss: string[] = ["a"];
const rows: { v: number }[] = [{ v: 1 }];
const s = "ab";
const t: [number, string] = [1, "x"];
const u8 = new Uint8Array(2);
const keyed: Record<number, string> = { 1: "one" };
const nested: number[][] = [[1]];
const fns: Record<string, () => number> = { a: () => 1 };
const i = xs.length + 4;
const k = "zz" + i;
console.log(typed[k] === undefined, xs[i] === undefined, ss[i] === undefined, rows[i] === undefined, s[i] === undefined, u8[i] === undefined, keyed[i] === undefined, nested[i] === undefined, fns[k] === undefined, t[0] === undefined);
let c = 0;
const n = (): number => { c++; return 7; };
const str = (): string => { c++; return "f"; };
console.log(typed[k] ?? n(), xs[i] ?? n(), ss[i] ?? str(), (rows[i] ?? { v: n() }).v, s[i] ?? str(), u8[i] ?? n(), keyed[i] ?? str(), nested[i] ?? [n()], (fns[k] ?? n)(), t[0] ?? n(), c);
console.log(typed.t ?? n(), xs[0] ?? n(), ss[0] ?? str(), (rows[0] ?? { v: n() }).v, s[0] ?? str(), u8[0] ?? n(), keyed[1] ?? str(), nested[0] ?? [n()], (fns.a ?? n)(), c);
const wide = (j: number): number | string => xs[j] ?? str();
console.log(wide(0), wide(9), c);
const chain = (j: number): number => xs[j] ?? typed["q" + j] ?? n();
console.log(chain(0), chain(9), c);
const { t: tt = n(), zz = n() } = typed;
console.log(tt, zz, c);
const [x0 = n(), x9 = n(), x10 = n()] = xs;
console.log(x0, x9, x10, c);
// Elements of a generic type, of a generator's results, and a field that is there.
const first = <T>(items: T[], at: number, make: () => T): T => items[at] ?? make();
console.log(first([1], 0, n), first([1], 3, n), first(["a"], 3, str), c);
function* two(): Generator<number, void> { yield 1; yield 2; }
const steps: IteratorResult<number, void>[] = [];
const walk = two();
for (let step = walk.next(); !step.done; step = walk.next()) steps.push(step);
const stepAt = (j: number): IteratorResult<number, void> => steps[j] ?? steps.at(-1)!;
console.log(stepAt(0).value, stepAt(9).value);
const row = rows[0]!;
console.log(row.v ?? n(), c);
export {};
