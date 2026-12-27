export {};
interface V { v: number }
interface R { v: number; readonly kind: string }
interface G { v: number; readonly twice: number }
interface K { v: number; make(n: number): string }
interface N { v: number; name: string; length: number }
class A { static v = 1; static readonly kind = "a"; static get twice(): number { return A.v * 2; } static make(n: number): string { return "made" + n + this.v; } constructor(x: number, y: number) { } }
class B extends A { static own = 2; }
const r: R = A; r.v = 2; console.log(A.v, r.kind);
const g: G = A; g.v = 3; console.log(A.v, g.twice);
const k: K = A; k.v = 4; console.log(A.v, k.make(1), typeof k);
const n: N = A; n.v = 5; console.log(A.v, n.name, n.length);
const kb: K = B; console.log(kb.v, kb.make(2));
const x: any = A; console.log(x.name, x.length, x.kind, x.twice, x.make(3));
function run(one: K): string { one.v += 1; return one.make(7); }
console.log(run(A), A.v, run({ v: 1, make: (q) => "lit" + q }));
interface Plain { w: number }
interface MaybeNamed { w: number; name?: string }
interface MaybeMade { w: number; make?: () => string }
interface Settable { w: number; doubled: number; readonly only: number }
class C { static w = 1; static make(): string { return "c"; } static get doubled(): number { return C.w * 2; } static set doubled(v: number) { C.w = v / 2; } static get only(): number { return 7; } }
const plain: Plain = C;
const named: MaybeNamed = plain; console.log(named.name, "name" in named);
const made: MaybeMade = plain; console.log(typeof made.make, made.make?.());
named.w = 5; console.log(C.w, made.w, plain.w);
const settable: Settable = C; settable.doubled = 20; console.log(C.w, settable.doubled, settable.only);
interface Loose { w: number; only: number }
const loose: Loose = C;
try { loose.only = 1; console.log("kept"); } catch (error) { console.log(error instanceof TypeError); }
class Failing { static w = 1; static get risky(): string { throw new Error("no"); } }
interface Risky { w: number; risky: string }
const risky: Risky = Failing;
try { console.log(risky.risky); } catch (error) { console.log((error as Error).message); }
// A plain write runs the setter alone, and one that reads runs both.
class Logged { static w = 1; static get level(): number { console.log("get"); return Logged.w; } static set level(v: number) { console.log("set"); Logged.w = v; } }
interface Leveled { w: number; level: number }
const leveled: Leveled = Logged;
leveled.level = 5; console.log(Logged.w);
leveled.level += 1; console.log(leveled.w);
// `length` without a constructor, and a method assigned through the view.
interface Sized { w: number; length?: number; make?: () => string }
const sized: Sized = plain; console.log(sized.length);
sized.make = () => "new"; console.log(sized.make?.(), made.make?.());
