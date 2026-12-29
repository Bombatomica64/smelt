export {};
// `T` stands only in a union of the parameter, so no argument decides it.
// A write through it reaches the caller's `Map` or `Set`.
function forget<T>(v: Map<string, T> | T): void { if (v instanceof Map) v.delete("a"); }
const m = new Map<string, number>([["a", 1], ["b", 2]]);
forget<number>(m);
console.log("map", m.size, m.has("a"));
function clearIt<T>(v?: Set<T> | T | null): string { if (v instanceof Set) { v.clear(); return "cleared"; } return "no"; }
const s = new Set<number>([1, 2]);
console.log(clearIt<number>(s), s.size);
