export {};
// `T` stands only in a union of the parameter, so no argument decides it.
// WRONG TODAY: Node prints `map 1 false` and `cleared 0`, the generated program `map 2 true`
// and `cleared 2`. The function takes `v` as an untyped value, so the write goes to a
// converted copy of the caller's `Map` or `Set`.
function forget<T>(v: Map<string, T> | T): void { if (v instanceof Map) v.delete("a"); }
const m = new Map<string, number>([["a", 1], ["b", 2]]);
forget<number>(m);
console.log("map", m.size, m.has("a"));
function clearIt<T>(v?: Set<T> | T | null): string { if (v instanceof Set) { v.clear(); return "cleared"; } return "no"; }
const s = new Set<number>([1, 2]);
console.log(clearIt<number>(s), s.size);
