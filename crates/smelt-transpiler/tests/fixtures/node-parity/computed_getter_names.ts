// A getter under a name the program computes can answer any read.
let n = 0;
const key = ["da", "x"].join("").slice(0, 2) + "y";
const o: any = { get [key]() { return ++n; } };
const p: any = {};
Object.defineProperty(p, key, { get: () => ++n });
console.log(o.day, n, p.day, n);
console.log(o.day - p.day, n);
const name: any = { get [Symbol.toStringTag]() { n++; return "Tag"; } };
console.log(String(name), n);
console.log(o.other || o.day, n);
export {};
