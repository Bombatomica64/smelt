// A union with a function or record arm keeps `null` and `undefined` apart.
type Run = (n: number) => number;
function pick(n: number): Run | undefined { return n > 0 ? (x) => x * n : undefined; }
function pickNull(n: number): Run | null { return n > 0 ? (x) => x + n : null; }
function word(v?: string | Run | null): string { return v === null ? "null" : v === undefined ? "undefined" : typeof v; }
function text(v?: string | Run | null): string { return typeof v === "function" ? "fn" + v(1) : String(v); }
function call(f: Run | string | null, n: number): string { if (f === null) return "none"; return typeof f === "string" ? f : String(f(n)); }
console.log(word(null), word(), word("s"), word(pick(1)), word(pick(0)), word(pickNull(0)));
console.log(text(pick(2)), text(pick(0)), text(pickNull(0)), text("s"));
console.log(call(null, 1), call("s", 1), call((x) => x * 2, 4));

interface Opts {
  run?: Run | string | null;
  pick: Record<string, number> | string | null;
  both: Map<string, number> | number[] | null | undefined;
}
function kinds(o: Opts): string {
  return [o.run === null, o.run === undefined, typeof o.run, o.pick === null, o.both === null, o.both === undefined].join();
}
const one: Record<string, number> = { a: 1 };
const map = new Map([["k", 1]]);
const all: Opts[] = [
  { run: null, pick: one, both: map },
  { pick: null, both: null },
  { run: (n) => n + 1, pick: "p", both: undefined },
  { run: "s", pick: { b: 2 }, both: [1] },
];
for (const o of all) console.log(kinds(o));
const held = all[0]!;
if (held.pick !== null && typeof held.pick !== "string") held.pick.z = 9;
console.log(one, held.pick === one, held.both === map);
console.log(JSON.stringify(all[1]), JSON.stringify(all[3]));
let slot: Run | string | null = null;
console.log(slot === null);
slot = (n) => n;
console.log(typeof slot, slot(3));
const loose: any = all[2];
const back: Opts = loose;
console.log(loose.pick, typeof back.run === "function" ? back.run(1) : "no");

// `null` that comes through `any`, which the checker lets into every type.
function p(x: string | number[]): string {
  if (x === null) return "null";
  return typeof x === "string" ? "text " + x : "list " + x.length;
}
function q(x: string | number): string { return `${x} ${typeof x} ${x == null}`; }
function r(x: string | number | undefined): string { return x === undefined ? "undefined" : x === null ? "null" : `${x}`; }
const hole: any = JSON.parse("null");
console.log(p(hole), p("a"), p([1, 2]), q(hole), q(1), q("b"));
console.log(r(hole), r(undefined), r(2));
