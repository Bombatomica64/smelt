// List and string methods on a field that a test or a write proved present.
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message); }
}
class Lists { both: number[] | null | undefined; opt?: string[]; text?: string; none: string | null | undefined; }
interface Node2 { tags?: string[]; name?: string; both?: number[] | null }
function all(xs: Lists): string { return [xs.both!.length].join(); }
report("set join", () => { const c = new Lists(); c.both = [1, 2]; return c.both.join("-"); });
report("set slice", () => { const c = new Lists(); c.both = [1, 2]; return c.both.slice(1).length; });
report("set search", () => { const c = new Lists(); c.both = [1, 2, 1]; return [c.both.indexOf(1), c.both.lastIndexOf(1), c.both.includes(2)].join(); });
report("set both", () => { const c = new Lists(); c.both = [3]; return all(c); });
report("set text", () => { const c = new Lists(); c.none = "abcb"; return [c.none.indexOf("b"), c.none.lastIndexOf("b"), c.none.includes("c"), c.none.slice(1)].join(); });
function tested(n: Node2 | null): string {
  if (!n) return "null";
  const list = n.tags ? n.tags.join("+") + n.tags.slice(1).join() + n.tags.indexOf("b") + n.tags.lastIndexOf("a") + n.tags.includes("a") : "no tags";
  const name = n.name ? n.name.slice(1) + n.name.indexOf("n") + n.name.lastIndexOf("n") + n.name.includes("m") : "no name";
  const both = n.both ? n.both.join() + n.both.includes(1) : "no both";
  return [list, name, both].join("|");
}
report("tested null", () => tested(null));
report("tested empty", () => tested({}));
report("tested full", () => tested({ tags: ["a", "b"], name: "nam", both: [1, 2] }));
report("tested both null", () => tested({ both: null }));
report("proof lost", () => { const n: Node2 = { tags: ["a"] }; const drop = (): void => { n.tags = undefined; }; if (n.tags) { drop(); return n.tags.join(); } return "none"; });
report("chain", () => { const n: Node2 = {}; return [n.tags?.join(), n.tags?.slice(1), n.name?.indexOf("a")].length; });
