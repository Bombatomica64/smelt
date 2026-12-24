// A map or set that a generic body hands to a dynamic slot stays the caller's.
function pass<T>(value: T, use: (v: unknown) => void): T { use(value); return value; }
function grow(v: unknown): void { if (v instanceof Map) v.set("k", 9); else if (v instanceof Set) v.add(9); }
const map = new Map<string, number>(); const set = new Set<number>();
console.log(pass(map, grow) === map, pass(set, grow) === set);
console.log(map.get("k"), set.has(9), map.size, set.size);
// The list of a bare `T` arm, reached through an optional field.
interface Slot<T> { held: T | string; rows?: T[] | string }
function numbers(): Slot<number> { return { held: 1, rows: [1] }; }
const slot = numbers();
if (slot.rows !== undefined) { if (typeof slot.rows !== "string") slot.rows.push(2); }
console.log(JSON.stringify(slot.rows));
export {};
