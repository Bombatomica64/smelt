// A dictionary spread into a wider dictionary.
type D = Record<string, number>;
type W = Record<string, number | string>;
type O = Record<string, number | undefined>;
function wide(d: D): string { const c: W = { ...d }; return JSON.stringify(c); }
function wideMore(d: D): string { const c: W = { z: "z", ...d, b: 7 }; return JSON.stringify(c); }
function two(d: D, e: Record<string, string>): string { const c: W = { ...d, ...e }; return JSON.stringify(c); }
function optional(d: D): string { const c: O = { ...d, q: undefined }; return Object.keys(c).join() + String(c.a); }
function returned(d: D): W { return { ...d }; }
function untyped(d: D): string { const c = { ...d, b: "x" }; return JSON.stringify(c); }
function same(d: D): string { const c: D = { ...d }; c.a = 5; return JSON.stringify(c) + JSON.stringify(d); }
const d: D = { a: 1, b: 2 };
console.log(wide(d));
console.log(wideMore(d));
console.log(two(d, { b: "t", c: "u" }));
console.log(optional(d));
console.log(JSON.stringify(returned(d)));
console.log(untyped(d));
console.log(same(d));
