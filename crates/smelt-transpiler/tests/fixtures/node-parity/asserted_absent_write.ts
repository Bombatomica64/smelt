// A write through an asserted value: JavaScript reads the object, runs the key
// and the new value, and only then finds nothing to write to.
class Link { next: Link | null = null; constructor(public id: number) {} }
interface Row { next?: Row; id: number; cells: number[] }
class Chain {
  head: Link | null = null; tail: Link | null = null; row: Row | undefined; pair: [number, number] | undefined; counts: Record<string, number> | null = null; both: number[] | null | undefined;
  push(id: number): void { const link = new Link(id); if (this.tail === null) { this.head = this.tail = link; } else { this.tail!.next = this.tail = link; } }
  ids(): string { const out: number[] = []; let at = this.head; while (at) { out.push(at.id); at = at.next; } return out.join(","); }
}
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message); }
}
/** Like `report`, for an error Node words by naming the expression or its key. */
function kind(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name); }
}
function log(s: string): string { console.log("ran", s); return s; }
function num(n: number): number { console.log("num", n); return n; }
report("chain", () => { const c = new Chain(); c.push(1); c.push(2); c.push(3); return c.ids(); });
report("local chain", () => { let t: Link | undefined = new Link(1); const h = t; (t as Link).next = t = new Link(2); t!.next = t = new Link(3); return [h.id, h.next!.id, h.next!.next!.id, t.id].join(); });
report("row chain", () => { let t: Row | undefined = { id: 1, cells: [] }; const h = t; t!.next = t = { id: 2, cells: [] }; return [h.id, h.next!.id, t.id].join(); });
report("replaced in rhs", () => { let t: Row | undefined = { id: 1, cells: [] }; const h = t; const swap = (): number => { t = { id: 9, cells: [] }; return 5; }; t!.id = swap(); return [h.id, t!.id].join(); });
report("absent rhs", () => { const c = new Chain(); c.row!.id = num(1); });
kind("absent key", () => { const c = new Chain(); (c.both as number[])[num(0)] = num(2); });
kind("absent null key", () => { const c = new Chain(); c.both = null; c.both![num(0)] = num(2); });
kind("absent read key", () => { const c = new Chain(); return c.both![num(0)]; });
report("both write", () => { const c = new Chain(); c.both = [1]; c.both![0] = num(7); c.both!.push(num(8)); (c.both as number[]).push(9); return c.both!.join(); });
report("record write", () => { const c = new Chain(); c.counts = { a: 1 }; c.counts!["b"] = num(2); (c.counts as Record<string, number>)["c"] = 3; return Object.keys(c.counts).join(); });
report("push absent", () => { const c = new Chain(); c.both!.push(num(1)); });
report("entry rhs", () => { const r: Record<string, Row> = {}; r["x"].id = num(4); });
report("entry rhs swap", () => { const a: Row = { id: 1, cells: [] }; const r: Record<string, Row> = { x: a }; const swap = (): number => { r["x"] = { id: 9, cells: [] }; return 5; }; r["x"].id = swap(); return [a.id, r["x"].id].join(); });
report("nested row", () => { const c = new Chain(); c.row = { id: 1, cells: [1] }; c.row!.cells[0] = num(3); (c.row as Row).cells.push(4); c.row!.id += num(5); c.row!.id++; return c.row!.cells.join() + "/" + c.row!.id; });
report("sort splice", () => { const c = new Chain(); c.both = [3, 1, 2]; c.both!.sort((a, b) => a - b); (c.both as number[]).splice(0, 1); c.both!.length = 1; return c.both!.join(); });
report("delete", () => { const c = new Chain(); c.counts = { a: 1, b: 2 }; delete c.counts!["a"]; return Object.keys(c.counts!).join(); });
report("compound absent", () => { const c = new Chain(); c.row!.id += num(1); });
report("increment absent", () => { const c = new Chain(); c.row!.id++; });
