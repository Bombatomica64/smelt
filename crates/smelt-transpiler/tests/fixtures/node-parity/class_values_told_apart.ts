// A class that leaves its function in any other way is another class at each call too.
const kept: any[] = [];
const byName = new Map<string, any>();
let last: any;
function pushed() { class A { v = 1; } kept.push(A); return new A(); }
function aliased() { class B { v = 1; } const C = B; return C; }
function assigned() { class D { v = 1; } last = D; return new D(); }
function mapped() { byName.set("e", class E { v = 1; }); return new (byName.get("e"))(); }
function argument() { class F { v = 1; } return register(F); }
function register(C: any) { kept.push(C); return new C(); }
function* yielded() { class G { v = 1; } yield G; }
function conditional(b: boolean) { class H { v = 1; } class I { v = 2; } return b ? H : I; }
function closure() { class J { v = 1; } return () => J; }
const p1 = pushed(), p2 = pushed();
console.log(p1 instanceof kept[0], p1 instanceof kept[1], kept[0] === kept[1]);
const B1 = aliased(), B2 = aliased();
console.log(new B1() instanceof B1, new B1() instanceof B2);
const d1 = assigned(), D1 = last; assigned();
console.log(d1 instanceof D1, d1 instanceof last);
const e1 = mapped(), E1 = byName.get("e"); mapped();
console.log(e1 instanceof E1, e1 instanceof byName.get("e"));
const f1 = argument(), f2 = argument();
console.log(f1 instanceof kept[2], f1 instanceof kept[3]);
const G1 = yielded().next().value as any, G2 = yielded().next().value as any;
console.log(new G1() instanceof G1, new G1() instanceof G2);
const H1 = conditional(true), H2 = conditional(true);
console.log(new H1() instanceof H1, new H1() instanceof H2);
const J1 = closure()(), J2 = closure()();
console.log(new J1() instanceof J1, new J1() instanceof J2);
