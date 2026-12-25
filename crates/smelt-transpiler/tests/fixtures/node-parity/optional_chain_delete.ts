let log: string[] = [];
function flush(label: string): void { console.log(label, log.join(" ")); log = []; }
interface Row { id: number; extra?: { note?: string; deep?: Row }; tags?: Record<string, number> }
const row: Row = { id: 1, extra: { note: "n", deep: { id: 2, tags: { a: 1, b: 2 } } } };
function read(ok: boolean): Row | undefined { log.push("read"); return ok ? row : undefined; }
function key(k: string): string { log.push("key-" + k); return k; }
console.log(read(true)?.extra?.deep?.tags?.[key("b")]); flush("records");
console.log(delete read(true)?.extra?.note, row.extra?.note); flush("delete");
console.log(delete read(false)?.extra?.note); flush("delete skipped");
