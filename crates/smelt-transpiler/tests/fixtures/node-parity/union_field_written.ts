interface Part { n: number; xs: number[] }
type Inner = { tag: "x"; n: number } | { tag: "y"; xs: number[] };
type U =
  | { kind: "a"; f: Part; o?: number }
  | { kind: "b"; f: Inner; o: string }
  | { kind: "c"; f: string | number; o?: string }
  | { kind: "d"; f: { length: number } };
function same(value: U): U { return value; }
function set(v: U, by: number): void {
  if (v.kind === "a") { v.f = { n: by, xs: [by] }; v.o = undefined; }
  if (v.kind === "b") { v.f = { tag: "x", n: by }; v.o = "s"; }
  if (v.kind === "c") { v.f = by + 1; v.o = undefined; }
  if (v.kind === "d") { v.f = [by, by]; }
}
function show(v: U): string {
  switch (v.kind) {
    case "a": return `a${v.f.n}${v.f.xs.join()}${v.o}`;
    case "b": return `b${v.f.tag === "x" ? v.f.n : v.f.xs.length}${v.o}`;
    case "c": return `c${v.f}${v.o}`;
    default: return `d${v.f.length}`;
  }
}
const all: U[] = [
  { kind: "a", f: { n: 0, xs: [] }, o: 3 },
  { kind: "b", f: { tag: "y", xs: [] }, o: "" },
  { kind: "c", f: "t", o: "q" },
  { kind: "d", f: { length: 9 } },
];
for (const one of all) { set(one, 4); console.log(show(one)); }
const p: U = { kind: "a", f: { n: 0, xs: [] } };
p.f = { n: 8, xs: [1, 2] };
p.o = 5;
console.log(show(p));
const q: U = { kind: "b", f: { tag: "y", xs: [1] }, o: "z" };
q.f = { tag: "x", n: 6 };
q.o = "w";
console.log(show(q));
const r: U = { kind: "d", f: { length: 1 } };
r.f = [1, 2, 3];
console.log(show(r));
const both = same(all[2]);
if (both.kind === "a" || both.kind === "c") { both.o = undefined; console.log(show(both)); }
type Wide = { kind: "a"; f: number[]; g: string } | { kind: "b"; f: number; g: string } | { kind: "c"; f: number };
function wide(value: Wide): Wide { return value; }
const v = wide({ kind: "b", f: 1, g: "x" });
if (v.kind === "b") { v.f = 2; v.f += 1; console.log(v.f); }
if (v.kind === "b" || v.kind === "c") { v.f = 7; console.log(v.f); }
if (v.kind === "a") { v.f = [1]; v.f.push(3); console.log(v.f.length); }
if (v.kind !== "c") { v.g = "y"; console.log(v.g); }
