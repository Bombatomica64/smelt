// The keys of a `Map` and the members of a `Set` that may be absent are found by identity, `NaN` and absences included.
interface Box { v: number }
const x: Box = { v: 1 };
const keyed = new Map<Box | undefined, string>([[x, "x"], [undefined, "none"]]);
keyed.set({ v: 1 }, "copy");
console.log(keyed.size, keyed.get(x), keyed.get({ v: 1 }), keyed.get(undefined), keyed.has(x), keyed.has({ v: 1 }));
function look(m: Map<Box | undefined, string>, k: Box | undefined): string { return m.get(k) ?? "missing"; }
console.log(look(keyed, x), look(keyed, undefined), look(keyed, { v: 1 }), keyed.delete(x), look(keyed, x), keyed.size);
const members = new Set<Box | null>([x, null, x, { v: 1 }]);
console.log(members.size, members.has(x), members.has({ v: 1 }), members.has(null), members.delete(x), members.has(x));
const counts = new Map<number | null, number>();
for (const n of [NaN, null, 0, NaN, -0, null, 3]) counts.set(n, (counts.get(n) ?? 0) + 1);
console.log(counts.size, counts.get(NaN), counts.get(null), counts.get(0), counts.get(3), counts.get(4));
const words = new Map<string | undefined, number>([["a", 1]]);
words.set(undefined, 2);
console.log(words.get("a"), words.get(undefined), words.get("b"), words.has("a"), words.delete(undefined), words.size);
export {};
