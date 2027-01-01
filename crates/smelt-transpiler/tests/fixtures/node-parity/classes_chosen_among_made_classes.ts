type Maker = new (...args: any[]) => { show(): string };
class A { show() { return "a"; } }
class B { show() { return "b"; } }
function M<T extends Maker>(Base: T) { return class Tagged extends Base { show() { return "<" + super.show() + ">"; } }; }
function N<T extends Maker>(Base: T) { return class Named extends Base { show() { return "{" + super.show() + "}"; } }; }
const once = [A, B].map(M);
for (const C of once.map(N)) console.log(new C().show(), C.name);
const mixed = [A, M(B), N(M(A))].map(N);
for (const C of mixed) console.log(new C().show());
for (const C of [A].map(M).map(M)) console.log(new C().show());
console.log(new (once.map(N)[0])() instanceof once[0], new (once.map(N)[0])() instanceof once[1]);
