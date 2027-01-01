// A `Map` or `Set` with an entry its declared type does not hold: only that entry is out of reach.
function attempt(name: string, run: () => string): void {
  try { console.log(name, run()); } catch (error) { console.log(name, (error as Error).message); }
}
const make = (): Map<string, number> => { const m = new Map<string, number>([["one", 1]]); const n: Map<string, unknown> = m; n.set("k", "x"); return m; };
const some = (): Set<number> => { const m = new Set<number>([1]); const n: Set<unknown> = m; n.add("x"); return m; };
attempt("copy", () => `${new Map(make()).get("one")}`);
attempt("copy size", () => `${new Map(make()).size}`);
attempt("keys", () => `${[...make().keys()][0]}`);
attempt("values", () => `${[...make().values()][0]}`);
attempt("entries", () => `${[...make()][0]}`);
attempt("array from", () => `${Array.from(make().entries())[0]}`);
attempt("forEach", () => { let first = ""; make().forEach((value, key) => { if (key === "one") { first += `${key}${value}`; } }); return first; });
attempt("forEach keys", () => { let keys = ""; make().forEach((_, key) => { keys += key; }); return keys; });
attempt("for skip", () => { let first = ""; for (const [key, value] of make()) { if (key === "one") { first += `${value}`; } } return first; });
attempt("overwrite", () => { const m = make(); m.set("k", 2); return JSON.stringify([...m]); });
attempt("delete", () => { const m = make(); m.delete("k"); return JSON.stringify([...m]); });
attempt("clone", () => `${structuredClone(make()).get("one")}`);
attempt("set copy", () => `${new Set(some()).has(1)}`);
attempt("set items", () => `${[...some()][0]}`);
attempt("set size", () => `${[...some()].length}`);
attempt("set each", () => { let seen = 0; some().forEach((value) => { if (value === 1) { seen += 1; } }); return `${seen}`; });
attempt("iterator", () => { const it = make().values(); return `${it.next().value}`; });
const m = new Map<string, number>([["one", 1]]);
const wide: Map<string, unknown> = m;
wide.set("k", "x");
m.forEach((value: unknown, key) => { console.log(key, value); });
console.log(m);
wide.forEach((value) => { console.log(value); });
for (const [key, value] of wide) { console.log(key, value); }
const copy = new Map(m);
const wideCopy: Map<string, unknown> = copy;
console.log(wideCopy.get("k"), copy === m, copy.size);
copy.delete("k");
console.log(m.size, copy.size);
const cloned: Map<string, unknown> = structuredClone(m);
console.log(cloned.get("k"));
const s = new Set<number>([1]);
const seen: Set<unknown> = s;
seen.add("x");
s.forEach((value: unknown) => { console.log(value); });
console.log(s);
const again: Set<unknown> = new Set(s);
console.log(again.has("x"), again.size, [...seen].join());
