// A generic function that answers `null` keeps `T`, so the caller gets its own value back.
function orNull<T>(value: T, n: number): T | null { if (n > 1) { return value; } return null; }
function draw<T>(items: readonly T[]): T | null { const max = items.length; if (max === 0) { return null; } return items[max - 1]!; }
function find<T>(items: T[], test: (item: T) => boolean): T | null { let found: T | null = null; for (const i of items) { if (test(i)) { found = i; } } return found; }
function either<T>(a: T | null, b: T): T { return a === null ? b : a; }
function chain<T>(items: T[], d: T): T { return either(draw(items), d); }
function state<T>(v: T | null): string { return v === null ? "null" : v === undefined ? "undefined" : "value"; }
function both<T>(v: T, n: number): T | null | undefined { if (n === 0) { return null; } if (n === 1) { return undefined; } return v; }
console.log(draw<number>([]) === null, draw<number>([]) === undefined, draw([1, 2]), draw(["a"]), String(draw<string>([])));
console.log(find([1, 2, 3], (i) => i < 3), find(["x"], (s) => s === "y"), typeof find<number>([], () => true));
console.log(chain([1, 2], 7), chain<string>([], "d"), draw([1, 2]) ?? 9, draw<number>([]) ?? 9);
const missing: (number | undefined)[] = [undefined];
const r = draw(missing); const e = draw<number | undefined>([]);
console.log(r, e, r === undefined, r === null, e === null, e === undefined);
const nulls: (number | null)[] = [null, 4];
const p = draw(nulls); const q = draw<number | null>([null]); const w = draw<number | null>([]);
console.log(p, q, w, q === null, w === null, q === undefined, q ?? "none", w ?? "none");
console.log(state(draw(missing)), state(draw(nulls)), state(draw<number>([])), state<number>(null), state<number | undefined>(undefined));
console.log(both(3, 0), both(3, 1), both(3, 2), both("a", 0) === null, both("a", 1) === undefined);
console.log(JSON.stringify([draw<number>([]), draw(["z"])]), JSON.stringify({ a: draw<string>([]), b: orNull(5, 2) }));
const kept: { v: number | null } = { v: draw([8]) };
kept.v = draw<number>([]);
console.log(kept, kept.v === null);
const list = [[1], [], [2, 3]].map((items) => draw(items));
console.log(list, list.filter((item) => item !== null).length);
const obj = { n: 1 };
const same = draw([obj]);
if (same !== null) { same.n = 5; }
console.log(obj.n, same === obj);
