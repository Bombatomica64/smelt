declare global {
  interface Array<T> { first(): T | undefined; plain(): number; mine(f: (x: T) => boolean): T[]; self(): this }
  interface String { shout(): string }
  interface Map<K, V> { toJSON(): [K, V][] }
  interface Object { tag(a?: number): string; kind(): string }
}

Object.defineProperty(Array.prototype, "first", {
  value: function <T>(this: T[]) { return this[0]; },
  writable: true,
  configurable: true,
});
Array.prototype.plain = function () { return this.length; };
Array.prototype.mine = function (f) { const out = []; for (const x of this) if (f(x)) out.push(x); return out; };
Array.prototype.self = function () { this.push(this[0]); return this; };
String.prototype.shout = function () { return this.toUpperCase(); };

// What a value without a type has.
const list: any = [5, 6];
const text: any = "abc";
console.log(list.first(), list.plain(), list.self(), text.shout(), typeof text.shout, "plain" in list);
const key: string = "plain", untyped: any = "first";
console.log(list["first"](), list[key](), list[untyped](), text["shout"](), list["length"], list[1]);
try { list.nothing(); } catch (e) { console.log((e as Error).message); }
console.log(Array.prototype.mine.length, [1].mine.call([4, 5], (x: number) => x > 4));

// `for..in` lists what was assigned, not what was defined.
const xs = [5, 6];
for (const k in xs) console.log(k);
for (const k in list) console.log(k);
console.log(Object.keys(xs), xs.mine((x) => x > 5));

// Every object has what `Object.prototype` gets, unless it has its own.
class A { constructor(public n: number) {} }
class B extends A { tag() { return "B's"; } }
Object.prototype.tag = function (a = 1) { return `tag${a}`; };
Object.prototype.kind = function () { return typeof this; };
const own: any = { kind: () => "own", a: 1 };
console.log(new A(1).tag(), new B(2).tag(), ({ a: 1 }).tag(2), "abc".tag(3), list.tag(), own.kind());
console.log((5).kind(), "x".kind(), list.kind(), [2].kind(), "tag" in new A(1), "tag" in new B(1));
for (const k in new A(1)) console.log(k);
for (const k in own) console.log(k);
delete (Object.prototype as any).kind;
for (const k in own) console.log(k);
console.log(typeof list.kind);

// `JSON.stringify` asks for this one.
(BigInt.prototype as any).toJSON = function () { return this.toString(); };
(Date.prototype as any).toJSON = function () { return "date"; };
const record: { at: Date; n: number } = { at: new Date(0), n: 1 };
console.log(JSON.stringify({ a: 1n, b: [2n] }), JSON.stringify(record), JSON.stringify(5n));
Map.prototype.toJSON = function () { return [...this]; };
console.log(JSON.stringify({ m: new Map([["k", 1]]) }));
class Point { constructor(public x: number) {} toJSON() { return `p${this.x}`; } }
console.log(JSON.stringify([new Point(1), null, undefined, "s", new Map()]));

export {};
