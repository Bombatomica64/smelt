let log: string[] = [];
function flush(label: string): void { console.log(label, log.join(" ")); log = []; }
interface Row { id: number; extra?: { note?: string; deep?: Row }; tags?: Record<string, number> }
const row: Row = { id: 1, extra: { note: "n", deep: { id: 2, tags: { a: 1, b: 2 } } } };
function read(ok: boolean): Row | undefined { log.push("read"); return ok ? row : undefined; }
function key(k: string): string { log.push("key-" + k); return k; }
console.log(read(true)?.extra?.deep?.tags?.[key("b")]); flush("records");
class Source {
  count = 0;
  async load(ok: boolean): Promise<Source | undefined> { this.count++; log.push("load"); return ok ? this : undefined; }
  value(): number { log.push("value"); return this.count; }
  async late(n: number): Promise<number> { log.push("late"); return n; }
}
const s = new Source();
console.log((await s.load(true))?.value()); flush("awaited head");
console.log((await (await s.load(true))?.load(true))?.value()); flush("awaited links");
console.log((await s.load(true))?.value().toFixed(await s.late(1))); flush("awaited argument");
console.log((await s.load(false))?.value().toFixed(await s.late(1))); flush("awaited argument skipped");
const found = new Map<string, Source>([["s", s]]);
console.log(found.get(key("s"))?.value().toString().length); flush("map read");
let cur: Source | undefined = s;
function next(): Source | undefined { const at = cur; cur = undefined; log.push("next"); return at; }
console.log(next()?.value(), next()?.value()); flush("changes after the first call");
export {};
