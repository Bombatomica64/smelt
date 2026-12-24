// `===` on `unknown` values that may be absent: `undefined` and `null` can come from
// the value and from the absence, and they are the same.
interface Box { v: number }
interface Slot { left?: unknown; right?: unknown; name: string }
const x: Box = { v: 1 }, y: Box = { v: 1 };
const map = new Map<string, unknown>([["n", 1], ["nan", NaN], ["u", undefined], ["z", null], ["x", x], ["y", y], ["s", "a"]]);
const keys = ["n", "nan", "u", "z", "x", "y", "s", "missing"];
const plain: unknown[] = [1, NaN, undefined, null, x, y, "a"];
function row(of: (key: string) => boolean): string { return keys.map((key) => (of(key) ? "1" : "0")).join(""); }
function oneSame(key: string, value: unknown): boolean { return map.get(key) === value; }
function otherDiffers(key: string, value: unknown): boolean { return value !== map.get(key); }
function twoSame(a: string, b: string): boolean { return map.get(a) === map.get(b); }
function ownSame(slot: Slot): boolean { return slot.left === slot.right; }
function find(items: unknown[], at: number): NonNullable<unknown> | null { return items[at] ?? null; }
function nullsSame(a: NonNullable<unknown> | null, b: NonNullable<unknown> | null): boolean { return a === b; }
function apartSame(a: NonNullable<unknown> | null, b: NonNullable<unknown> | undefined): boolean { return a === b; }
function maybeSame(a: NonNullable<unknown> | null | undefined, b: unknown): boolean { return a === b; }
function erased<T>(items: Map<string, T>, key: string, value: T): boolean { return items.get(key) === value; }
for (const value of plain) console.log(row((key) => oneSame(key, value)), row((key) => otherDiffers(key, value)));
for (const a of keys) console.log(row((key) => twoSame(a, key)));
console.log(ownSame({ name: "a" }), ownSame({ left: undefined, name: "a" }), ownSame({ left: null, name: "a" }), ownSame({ left: x, right: x, name: "a" }), ownSame({ left: x, right: y, name: "a" }));
console.log(nullsSame(null, null), nullsSame(find(plain, 2), null), nullsSame(find(plain, 4), x), nullsSame(x, y), nullsSame(null, 1));
console.log(apartSame(null, undefined), apartSame(null, x), apartSame(x, undefined), apartSame(x, x), apartSame(NaN, NaN));
console.log(maybeSame(null, null), maybeSame(undefined, null), maybeSame(undefined, undefined), maybeSame(null, undefined), maybeSame(x, x), maybeSame(1, "1"));
console.log(erased(map, "x", x), erased(map, "x", y), erased(map, "missing", undefined), erased(map, "z", undefined), erased(map, "nan", NaN), erased(new Map([["a", 1]]), "a", 1), erased(new Map([["a", 1]]), "b", 1));
export {};
