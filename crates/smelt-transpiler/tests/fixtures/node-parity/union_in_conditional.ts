interface A { kind: "a"; f: number[] }
interface C { kind: "c"; f: number[] }
interface D { kind: "d"; f: number[]; g: string }
type U = A | C | D;
function make(at: number): U { return at > 0 ? { kind: "a", f: [1] } : { kind: "c", f: [2] }; }
function made(at: number): U { const v: U = at > 1 ? { kind: "a", f: [1] } : at > 0 ? { kind: "c", f: [2, 3] } : { kind: "d", f: [], g: "g" }; return v; }
for (const v of [make(0), make(1), made(0), made(1), made(2)]) {
  if (v.kind === "c") { v.f.push(3); console.log("c", v.f.join()); }
  switch (v.kind) { case "a": console.log("A", v.f.length); break; case "c": console.log("C", v.f.length); break; case "d": console.log("D", v.g); }
}
