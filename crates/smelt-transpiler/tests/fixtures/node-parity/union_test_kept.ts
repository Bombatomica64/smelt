type U = { kind: "a"; f: number[]; t: { n: number } } | { kind: "b"; g: string } | { kind: "c"; f: number[]; t: { n: number } };
function make(at: number): U { if (at > 1) { return { kind: "a", f: [1, 2], t: { n: 1 } }; } if (at > 0) { return { kind: "b", g: "g" }; } return { kind: "c", f: [3], t: { n: 5 } }; }
for (const at of [0, 1, 2]) {
  const v = make(at);
  const has = v.kind === "a" || v.kind === "c";
  if (has) {
    console.log(v.f.filter((x) => x > 1).length, v.f.length, v.t.n);
    v.t.n += 2; v.f.push(4); v.f = [...v.f, 9]; v.t = { n: v.t.n + 1 };
    console.log(v.f.join(), v.t.n, v);
  } else { console.log(v.g.length); v.g = "h"; }
  console.log(JSON.stringify(v));
  const f = (): number => (has ? v.f.length : 0);
  console.log(f());
}
type Pair = { kind: "a"; g: number } | { kind: "b"; g: number; f: number[] };
const list: Pair[] = [{ kind: "b", g: 1.5, f: [1, 2] }, { kind: "a", g: 1 }];
function run(at: number): void {
  const e = list[at]!;
  const isB = e.kind === "b";
  const total = isB ? e.f.length : 0;
  if (isB) { e.f[0] = 9; e.f.push(3); }
  if (!isB) { console.log(e.g, total); } else { console.log(e.f.join(), total); }
  if (e.kind !== "b") { throw new Error("a"); } else { e.g = Math.ceil(e.g); }
  if (e.g < 5) { console.log(e.f.map((x) => x + 1).length, e.g); }
}
for (const at of [0, 1]) {
  try { run(at); } catch (error) { console.log(error instanceof Error ? error.message : "?"); }
}
type Three = { kind: "a"; x: number } | { kind: "b"; y: string[] } | { kind: "c"; z: string };
function rest(three: Three): string {
  if (three.kind === "a" || three.kind === "b") {
    if (three.kind === "a") { return `a${three.x}`; }
    return `b${three.y.length}`;
  }
  return three.z;
}
const threes: Three[] = [{ kind: "a", x: 1 }, { kind: "b", y: ["p"] }, { kind: "c", z: "z" }];
console.log(threes.map((three) => rest(three)).join());
type Ending = { kind: "a"; f: number[] } | { kind: "b"; g: string } | { kind: "none" };
function ending(e: Ending): string {
  const isA = e.kind === "a";
  if (isA) { return "a" + e.f.length; }
  if (e.kind !== "b") { return "none"; } else { e.g += "!"; }
  return e.g;
}
console.log(ending({ kind: "a", f: [1] }), ending({ kind: "b", g: "x" }), ending({ kind: "none" }));
type Plain = { kind: "p"; n: number; w: string }; type Flat = { kind: "f"; w: string };
type Assigned = Plain | Flat | { kind: "none" };
function assigned(start: Assigned, other: Assigned): string {
  let event = start;
  if (event.kind === "none") return "end";
  event = event.w === "1" ? other : { kind: "none" };
  return event.kind;
}
console.log(assigned({ kind: "p", n: 1, w: "1" }, { kind: "f", w: "2" }), assigned({ kind: "p", n: 1, w: "3" }, { kind: "f", w: "2" }), assigned({ kind: "p", n: 1, w: "1" }, { kind: "none" }));
