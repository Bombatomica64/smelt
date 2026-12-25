// A getter an untyped record holds runs at each read of its property, however
// the key and the record are spelled.
let n = 0;
const d: Record<string, unknown> = { get x() { return ++n; }, y: 1 };
const read = (key: string): unknown => d[key] || 100;
console.log(read("x"), read("y"), read("z"), n);
const maybe = (r: Record<string, unknown> | undefined): unknown => r?.x;
const fallback = (v: number | undefined, r: Record<string, unknown> | undefined): unknown => v ?? r?.x;
console.log(maybe(d), maybe(undefined), n);
console.log(fallback(1, d), n, fallback(undefined, d), n);
const keyed: Record<PropertyKey, unknown> = { get x() { return ++n; }, y: 1 };
const key: PropertyKey = "x";
console.log(keyed[key], keyed.x, keyed[key] || 100, n);
console.log(Object.keys(keyed), Object.values(keyed), Object.entries(keyed), n);
const counts: Record<PropertyKey, number> = { get x() { return ++n; }, y: 1 };
console.log(counts[key], counts.x, counts[key] || 100, n);
console.log(Object.keys(counts), n, Object.values(counts), n);
export {};
