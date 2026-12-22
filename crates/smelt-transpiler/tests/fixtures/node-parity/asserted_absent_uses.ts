// An absent value behind an assertion is still absent: a test finds it, and only
// a use as an object throws.
interface User { name: string; tags: string[]; next?: User }
interface Holder { user: User | null; items: string[] | undefined }
class Node2 { left: Node2 | null = null; constructor(public id: number) {} leftId(): number { return this.left!.id; } setLeft(n: Node2): void { (this.left as Node2).left = n; } }
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message); }
}
/** Like `report`, for an error Node words by naming the expression or its key. */
function kind(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name); }
}
function mk(there: boolean): User | undefined { return there ? { name: "a", tags: ["t"] } : undefined; }
function mkNull(there: boolean): User | null { return there ? { name: "a", tags: ["t"] } : null; }
function log(s: string): string { console.log("ran", s); return s; }
function asUser(u: User | undefined): User { return u as User; }
function firstTag<T extends User>(u: T | undefined): string { return u!.tags[0]; }
function pick<T>(xs: T[] | undefined, i: number): T { return (xs as T[])[i]; }
for (const there of [true, false]) {
  const u = mk(there), n = mkNull(there);
  report("unused local", () => { const v = u as User; return "ok" + (v === undefined); });
  report("tested local", () => { const v = u as User; if (v) return v.name; return "none"; });
  report("tested early", () => { const v = n as User; if (!v) return "none"; return v.name + v.tags.length; });
  report("tested && ", () => { const v = u as User; return v && v.name; });
  report("tested cast", () => (u as User) ? "yes" : "no");
  report("coalesce", () => ((u as User) ?? { name: "d", tags: [] }).name);
  report("or", () => ((n as User) || { name: "d", tags: [] }).name);
  report("ternary", () => (u ? (u as User) : { name: "e", tags: [] }).name);
  report("proven", () => { if (u) { return u!.name + (u as User).tags[0]; } return "skip"; });
  report("null eq", () => (n as User) === null);
  report("undef eq", () => (u as User) == undefined);
  report("typeof", () => typeof (u as User));
  kind("returned", () => { const v = asUser(u); return v.name; });
  report("generic", () => firstTag(u));
  kind("generic list", () => pick(there ? [4, 5] : undefined, 1));
  report("order call", () => (u as User).tags.push(log("arg")));
  report("order write", () => { (u as User).name = log("rhs"); return u!.name; });
  report("index write", () => { (n as User).tags[0] = log("rhs"); return n!.tags[0]; });
  report("compound", () => { u!.name += "!"; return u!.name; });
  report("captured", () => { const v = u as User; const f = () => v.name; return f(); });
  report("reassigned", () => { let v = u as User; v = { name: "q", tags: [] }; return v.name; });
  const h: Holder = { user: n, items: there ? ["i"] : undefined };
  report("field of field", () => h.user!.name);
  report("field list", () => { h.items!.push("j"); return h.items!.length; });
  report("field cast list", () => (h.items as string[]).map((x) => x + "!").join(","));
  report("filter", () => (h.items as string[]).filter((x) => x === "i").length);
  report("for in keys", () => Object.keys(u as User).length);
  const root = new Node2(1); if (there) root.left = new Node2(2);
  report("this !", () => root.leftId());
  report("this write", () => { root.setLeft(new Node2(3)); return root.left!.left!.id; });
  report("deep next", () => u!.next!.next!.name);
  const m = new Map<string, User>(); if (there) m.set("k", { name: "m", tags: [] });
  report("map get !", () => m.get("k")!.name);
  report("map get as", () => (m.get("k") as User).tags.length);
  report("find !", () => [1, 2].find((x) => x > (there ? 1 : 5))!.toFixed(1));
  report("pop !", () => (there ? ["zz"] : [] as string[]).pop()!.length);
  report("number", () => (([7] as number[]).at(there ? 0 : 4) as number).toFixed(0));
}
async function later(u: User | undefined): Promise<string> { await Promise.resolve(); return (u as User).name; }
later(undefined).catch((error: Error) => console.log("async", error.name, error.message));
function proven(u: User | undefined): string { if (!u) { return "none"; } return u!.name + (u as User).tags.length; }
console.log(proven({ name: "p", tags: ["t"] }), proven(undefined));
