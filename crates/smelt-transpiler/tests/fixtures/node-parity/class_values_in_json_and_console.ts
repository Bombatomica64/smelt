class K { static v = 1; static w = { z: 2 }; static f(): number { return 3; } m(): number { return 1; } }
class Sub extends K { static u = "x"; }
class Empty {}
class Own { static toJSON(): string { return "J!"; } }
class Ring { static self: any = null; static k = 1; }
Ring.self = Ring;
interface Shape { v: number }
interface Holder { shape: Shape; n: number }
function id<T>(value: T): T { return value; }
const shape: Shape = id<any>(K);
const plain: Shape = { v: 4 };
const untyped: any = K, nested: any = { k: K, n: 1 }, list: any = [K];
const holder: Holder = { shape, n: 2 };

// A class is a function: it has no JSON text, wherever it is.
console.log(JSON.stringify({ k: K, n: 1 }), JSON.stringify([K, Empty, 1]), JSON.stringify(untyped));
console.log(JSON.stringify(shape), JSON.stringify([shape]), JSON.stringify(holder), JSON.stringify(plain));
console.log(JSON.stringify(nested), JSON.stringify(list), JSON.stringify({ x: nested, y: list }));
console.log(JSON.stringify({ k: K, a: [K], n: 1 }, null, 2));
console.log(JSON.stringify([Own, { j: Own }]));
console.log(JSON.stringify({ k: K, n: 1 }, ["k", "n"]));
console.log(JSON.stringify({ k: K, n: 1 }, (_key, value) => typeof value === "function" ? "fn" : value));

// The console draws it with its static fields.
console.log(untyped, shape, Sub, Empty, plain);
console.log(nested, list, holder, [Sub, Empty], { k: Sub });
console.log(new Map<string, unknown>([["k", K]]), new Set<unknown>([K]));
console.log(Ring);
console.log({ x: { y: { z: K, e: Empty, w: { deep: K } } } });
untyped.extra = 5;
console.log(untyped);
export {};
