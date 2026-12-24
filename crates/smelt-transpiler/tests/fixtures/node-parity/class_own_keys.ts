class Plain { a = 1; b?: number; c: string | undefined; d: number | undefined; }
class Base { x?: string; y = 2; }
class Derived extends Base { z?: number; w: string; constructor() { super(); this.w = "w"; } }
class Never { p: number; q: string; constructor(p: number) { this.q = "q"; this.p = p; } }
class Later { v?: number; set(v: number): this { this.v = v; return this; } }
class Hidden { private inner?: string; protected other?: number; readonly fixed?: boolean; #secret?: number; static st?: number; }
class Boxed<T> { value?: T; size = 0; }
interface Shape { a: number; b?: number }
const plain = new Plain();
console.log(Object.keys(plain).join(), JSON.stringify(plain), "b" in plain, Object.hasOwn(plain, "c"));
console.log(plain);
console.log(Object.keys(new Derived()).join(), Object.entries(new Derived()).length);
console.log(Object.keys(new Never(1)).join(), new Never(1));
const later = new Later();
console.log(Object.keys(later).join(), Object.keys(later.set(3)).join(), later);
console.log(Object.keys(new Hidden()).join(), new Hidden(), Object.keys(Hidden).join());
console.log(Object.keys(new Boxed<string>()).join(), new Boxed<number>());
console.log({ ...plain }, Object.values(plain));
for (const key in new Base()) console.log(key);
const shape: Shape = new Plain();
console.log(Object.keys(shape).join(), JSON.stringify(shape));
delete plain.b;
console.log(Object.keys(plain).join(), plain);
const copy = Object.assign({}, new Later());
console.log(copy, Object.keys(copy).length);
const { a, ...rest } = new Plain();
console.log(a, rest, Object.keys(rest).join());
function drop(shape: Shape): string { delete shape.b; return Object.keys(shape).join(); }
console.log(drop(new Plain()), drop({ a: 1, b: 2 }), "b" in new Plain());
class Again extends Plain { b = 5; }
const again = new Again();
console.log(Object.keys(again).join(), delete again.b, Object.keys(again).join(), JSON.stringify(again));
