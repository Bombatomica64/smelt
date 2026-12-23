// A value of one class or another, where a class above both is expected.
export {};
class A { constructor(readonly n: number) {} }
class B extends A { constructor(n: number, readonly m: number) { super(n); } }
class C extends A {}
class D extends B {}
class V { constructor(readonly n: number) {} }
class W extends V {}
function pick(i: number): A { return i > 0 ? new A(i) : new B(i, 9); }
function read(a: A): number { return a.n; }
function wide(flag: number): B | C { return flag > 0 ? new B(1, 2) : new C(3); }
function maybe(flag: number): A | undefined { return flag > 0 ? new B(1, 2) : flag < 0 ? new D(4, 5) : undefined; }
function mixed(flag: number): A | string { const v = flag > 0 ? new B(1, 2) : "none"; return v; }
const items: A[] = [];
for (let i = 0; i < 3; i++) { items.push(i % 2 === 0 ? new A(i) : new B(i, 7)); }
console.log(items);
console.log(pick(1), pick(0));
const w: A = wide(1); const x: A = wide(0);
console.log(w, x, w instanceof B, x instanceof B);
console.log(read(wide(1)) + read(wide(0)));
console.log(maybe(1), maybe(0), maybe(-1));
console.log(mixed(1), mixed(0));
const vs: V[] = [];
for (let i = 0; i < 2; i++) { vs.push(i > 0 ? new V(i) : new W(i)); }
let total = 0; for (const v of vs) { total += v.n; }
console.log(total, vs.length);
