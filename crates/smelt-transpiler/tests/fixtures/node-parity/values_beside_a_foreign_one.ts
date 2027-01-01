// What a wider view stored beside the values of the narrow type leaves them as they are.
interface Cell<V> { value: V; items: V[]; byName: Map<string, V>; }
const make = (): Cell<number> => ({ value: 1, items: [1, 2], byName: new Map([["one", 1]]) });
const a = make();
const wide: Cell<unknown> = a;
wide.items.push("x");
console.log(a.items[0], a.items[1]);
a.items.push(3);
console.log(wide.items[2]);
wide.byName.set("k", "x");
console.log(a.byName.get("one"));
const m = new Map<string, number>([["one", 1]]);
const n: Map<string, unknown> = m;
n.set("k", "x");
console.log(m.get("one"), n.get("k"), n.size);
for (const value of m.values()) { console.log(value); break; }
for (const [key, value] of m) { console.log(key, value); break; }
m.set("k", 4);
console.log(n.get("k"), [...m.values()].join());
const s = new Set<number>([1]);
const t: Set<unknown> = s;
t.add("x");
for (const member of s) { console.log(member); break; }
console.log(s.has(1), t.has("x"));
const c = make();
const either: Cell<number | string> = c;
either.items.push("x");
c.items.push(3);
console.log(either.items[2], c.items[0]);
either.value = 5;
either.items[0] = 9;
console.log(c.items[0], c.items.length);
const counts = new Map<string, number>([["a", 1]]);
const lists = new Map<string, number[]>([["a", [1]]]);
const anyCounts: Map<string, unknown> = counts;
const anyLists: Map<string, unknown> = lists;
anyCounts.set("k", "x");
anyLists.set("k", "x");
counts.set("a", (counts.get("a") ?? 0) + 1);
counts.set("b", (counts.get("b") ?? 0) + 1);
lists.get("a")?.push(2);
if (!lists.has("c")) { lists.set("c", []); }
lists.get("c")!.push(3);
console.log(counts.size, counts.get("a"), counts.get("b"), anyCounts.get("k"));
console.log(lists.size, JSON.stringify([lists.get("a"), lists.get("c")]), anyLists.get("k"));
