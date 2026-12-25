interface Opt { id?: string; n: number }
interface Req { id: string }
type Known = Opt & Req;
const k: Known = { id: "x", n: 1 };
console.log(k.id.length, k.n, JSON.stringify(k));
const o: Opt = k; o.id = "longer"; console.log(k.id.length);
type Wide = { v: string | number; w?: string | null } & { v: number | boolean; w: string | null | undefined };
const w: Wide = { v: 4, w: null }; console.log(w.v + 1, w.w, JSON.stringify(w));
type Never = { k: "a" } & { k: "b" };
function no(x: Never | string): string { return x; }
console.log(no("s"));
type Half = { a: string } & { a: number; c: number };
function half(x: Half | null): string { return x === null ? "none" : String(x.c); }
console.log(half(null));
type Deep = { inner: { x: number } } & { inner: { y: number }; z: number };
const d: Deep = { inner: { x: 1, y: 2 }, z: 3 };
const inner: { y: number } = d.inner; inner.y = 20;
console.log(d.inner.x, d.inner.y, JSON.stringify(d));
type Mode = { mode: "a" | "b" | "c" } & { mode: "b" | "c" | "d" };
const mode: Mode = { mode: "b" }; console.log(mode.mode);
interface F1 { f(x: number): string; tag: string } interface F2 { g?: (y: string) => number }
type F = F1 & F2;
const f: F = { tag: "t", f(x) { return this.tag + x; }, g: (y) => y.length };
console.log(f.f(3), f.g?.("four"), f.g !== undefined);
interface Animal { name: string } interface Dog extends Animal { bark: boolean }
const pet: Animal & Dog = { name: "Rex", bark: true };
const dog: Dog = pet; dog.name = "Max"; console.log(pet.name, pet.bark);
type Same = { a: number } & { a: number }; const s: Same = { a: 1 }; console.log(s);
type E = {} & { q: number }; const e: E = { q: 3 }; console.log(e.q);
type Pk = Pick<Dog, "bark"> & Omit<Known, "n"> & Partial<Animal>;
const pk: Pk = { bark: false, id: "i" }; console.log(JSON.stringify(pk), pk.name, "name" in pk);
type Later = First & Second; 
function later(l: Later): number { const s: Second = l; s.two = 9; return l.one + l.two; }
interface First { one: number } interface Second { two: number }
console.log(later({ one: 1, two: 2 }));
interface Kid extends Known { extra: number }
const kid: Kid = { id: "kid", n: 2, extra: 3 }; const kn: Known = kid; kn.n = 50; console.log(kid.n, kid.id, kid.extra, JSON.stringify(kid));
