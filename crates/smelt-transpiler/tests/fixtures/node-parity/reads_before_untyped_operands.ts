// What a later operand does with an untyped value (its `length`, its text, its
// iterator) leaves the value an earlier operand already read.
function pair(a: unknown, b: unknown): string { return `${a}|${b}`; }
class Box { n = 1; }
const o = new Box();
class Sized { get length(): number { o.n++; return 3; } }
const any: any = new Sized();
const lit: any = { get length(): number { o.n++; return 4; } };
const own: unknown = { get [Symbol.toStringTag](): string { o.n++; return "T"; } };
console.log(pair(o.n, any.length), pair(o.n, lit.length), pair(o.n, Object.prototype.toString.call(own)));
console.log(pair(o.n, lit["length"]), pair(o.n, any.length === 0), pair(o.n, Object.assign({}, lit).length));
console.log(pair(o.n, [].concat(lit).length), pair(o.n, Array.prototype.slice.call(lit, 0, 1).length));
console.log(pair(o.n, structuredClone({ a: 1 }).a), pair(o.n, Object.freeze(lit) === lit));
console.log(pair(o.n, lit == 4), pair(o.n, -lit), pair(o.n, !lit));
const key: any = { toString(): string { o.n++; return "k"; } };
console.log(pair(o.n, ({ [key]: 1 } as any).k), pair(o.n, { k: 6 }[key as string]), pair(o.n, "a" + key), pair(o.n, key == "k"));
console.log(pair(o.n, [1, 2, 3].slice(key).length), pair(o.n, [3].indexOf(key)), pair(o.n, isNaN(key)), pair(o.n, new Error(key).message));
console.log(pair(o.n, encodeURIComponent(key)), pair(o.n, key in { k: 1 }), pair(o.n, Object.hasOwn({ k: 1 }, key)), pair(o.n, [key, key].join()));
console.log(pair(o.n, [[key]].flat().length), pair(o.n, Symbol(key).description), pair(o.n, JSON.parse('"' + key + '"')));
export {};
