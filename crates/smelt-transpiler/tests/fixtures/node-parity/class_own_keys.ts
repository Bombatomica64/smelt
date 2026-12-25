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
class Again extends Plain { b?: number = 5; }
const again = new Again();
console.log(Object.keys(again).join(), delete again.b, Object.keys(again).join(), JSON.stringify(again));
class Failure extends Error { code?: number; constructor(message: string) { super(message); } }
const failure = new Failure("f");
const seen: unknown = failure;
console.log(Object.keys(seen as object).join(), "code" in failure);

// Never shared, so held by value where that is enough.
class Alone { a = 1; b?: number; c?: string; note: string | null = null; }
const one = new Alone();
console.log(Object.keys(one).join(), "b" in one, JSON.stringify(one));
delete one.b;
console.log(Object.keys(one).join(), "b" in one, "c" in one, JSON.stringify(one));
one.b = 2;
console.log(Object.keys(one).sort().join(), one.b, "b" in one);
class Text { constructor(public name: string, public tag?: string) {} show(): string { return `${this.name}:${this.tag}`; } }
const text = new Text("x");
delete text.tag;
console.log(text.show(), Object.keys(text).join(), Object.keys(new Text("y", "z")).join(), text);
const back = JSON.parse(JSON.stringify(new Text("j"))) as { name: string; tag?: string };
console.log(back.tag === undefined, "tag" in back);
class Stopped extends DOMException { detail?: number; constructor() { super("stopped"); } }
const stopped = new Stopped();
const erasedStop: unknown = stopped;
console.log(Object.keys(erasedStop as object).includes("stack"), "detail" in stopped);
