// A join keeps every kind of value it can answer: `w ?? (up ? record : 7)`
// answers a record of one type, a record of another, or a number.
interface Rec { column: number; }
interface P { x: number; }
interface Q { x: number; tag: string; }
const cursor: Rec = { column: 4 };
const p: P = { x: 1 };
const q: Q = { x: 2, tag: "q" };
const show = (v: unknown): string => JSON.stringify(v) ?? "undefined";

function recordOrNumber(w: Rec | undefined, up: boolean) { return w ?? (up ? cursor : 7); }
function inlineRecord(w: { column: number } | undefined, up: boolean) { return w ?? (up ? cursor : 7); }
function declared(w: Rec | undefined, up: boolean): Rec | number { return w ?? (up ? cursor : 7); }
function textOrNumber(w: Rec | null, up: boolean) { return w ?? (up ? "s" : 7); }
function recordOrText(w: number | undefined, up: boolean) { return w ?? (up ? cursor : "x"); }
function absent(w: Rec | undefined, v: Rec | number | undefined) { return w ?? v; }
function orNull(w: Rec | undefined, up: boolean) { return w ?? (up ? cursor : null); }
function lists(w: string[] | undefined, up: boolean) { return w ?? (up ? [1] : "none"); }
function unionLeft(w: Rec | number | undefined, up: boolean) { return w ?? (up ? cursor : "z"); }
function unionRight(w: Rec | undefined, u: Rec | number) { return w || u; }
function truthy(w: string | undefined, up: boolean) { return w || (up ? 1 : false); }
function wider(w: P | undefined, up: boolean) { return w ?? (up ? q : "none"); }
function widerList(w: P[] | undefined, up: boolean) { return w ?? (up ? [q] : []); }
function listOf(w: string | null, n: number) { return w ?? [n]; }
function mixedList(w: number[] | undefined, n: string) { const r = w ?? [n, "k"]; return r.map((v) => typeof v).join(); }
function nested(w: boolean | undefined, up: number) { return w ?? (up > 1 ? "big" : up > 0 ? up : null); }
function closure(w: (() => number) | undefined, up: boolean) { return w ?? (up ? () => 5 : 6); }
function literals(w: { a: number } | undefined, up: boolean) { return w ?? (up ? { a: 1, b: 2 } : { a: 3 }); }

const picked = recordOrNumber(undefined, true);
const number = recordOrNumber(undefined, false);
console.log(typeof picked === "number" ? picked : picked.column, typeof number === "number" ? number : number.column);
console.log(show(recordOrNumber({ column: 1 }, true)), show(picked), show(number), picked === cursor);
console.log(show(inlineRecord({ column: 0.5 }, true)), show(inlineRecord(undefined, true)), show(inlineRecord(undefined, false)));
console.log(show(declared({ column: 1 }, true)), show(declared(undefined, true)), show(declared(undefined, false)));
console.log(show(textOrNumber({ column: 1 }, true)), show(textOrNumber(null, true)), show(textOrNumber(null, false)));
console.log(show(recordOrText(0, true)), show(recordOrText(undefined, true)), show(recordOrText(undefined, false)));
console.log(show(absent(cursor, 2)), show(absent(undefined, 2)), show(absent(undefined, undefined)));
console.log(show(orNull(undefined, true)), show(orNull(undefined, false)));
console.log(show(lists(["q"], true)), show(lists(undefined, true)), show(lists(undefined, false)));
console.log(show(unionLeft(3, true)), show(unionLeft(undefined, true)), show(unionLeft(undefined, false)));
console.log(show(unionRight(undefined, 6)), show(unionRight(cursor, 6)), show(truthy("", true)), show(truthy("", false)));
console.log(wider(p, true), wider(undefined, true), wider(undefined, false));
console.log(widerList(undefined, true), widerList(undefined, false), widerList([p], true));
console.log(listOf("s", 1), listOf(null, 1), mixedList(undefined, "z"), mixedList([1], "z"));
console.log(nested(false, 1), nested(undefined, 2), nested(undefined, 1), nested(undefined, 0));
console.log(literals(undefined, true), literals(undefined, false), literals({ a: 9 }, true));
const made = closure(undefined, true);
console.log(typeof made === "function" ? made() : made, closure(undefined, false));
