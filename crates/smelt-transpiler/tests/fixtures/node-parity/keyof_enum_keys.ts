// Keys of a known record: an enum where they are written in the source, text where they come from outside.
interface Row { id: number; name: string; note?: string; limit: number | null; tags: string[]; done: boolean }
const fresh = (id: number): Row => ({ id, name: "n" + id, limit: null, tags: ["t" + id], done: false });
function read(row: Row, key: keyof Row): Row[keyof Row] { return row[key]; }
function size(row: Row, key: "id" | "limit"): number | null { return row[key]; }
function store(row: Row, key: "id" | "limit", value: number): void { row[key] = value; }
function label(row: Row, key: "name" | "note", value: string): string | undefined { const was = row[key]; row[key] = value; return was; }
function bump(row: Row, key: "id"): number { return (row[key] += 1) + row[key]++; }
function clear(row: Row, key: "note"): void { row[key] = undefined; }
function force(row: Row, key: keyof Row, value: unknown): void { row[key] = value as never; }
const row = fresh(1);
const keys: (keyof Row)[] = ["id", "name", "note", "limit", "tags", "done"];
console.log(keys.map((key) => String(read(row, key))).join("|"));
store(row, "id", 5); store(row, "limit", 6);
console.log(size(row, "id"), size(row, "limit"), label(row, "note", "x"), label(row, "name", "y"), row.note, row.name);
console.log(bump(row, "id"), row.id);
clear(row, "note");
console.log(row.note, "note" in row);
force(row, "id", 40); force(row, "name", "forced"); force(row, "done", true);
console.log(row.id, row.name, row.done);
(read(row, "tags") as string[]).push("more");
console.log(row.tags.join());
// The key is evaluated before the value, and each once.
const order: string[] = [];
const pick = (key: "id" | "limit"): "id" | "limit" => { order.push("key"); return key; };
const give = (value: number): number => { order.push("value"); return value; };
row[pick("limit")] = give(3);
console.log(order.join(), row.limit);
// A key that code then changes while the value is computed.
let now: "id" | "limit" = "id";
const turn = (): number => { now = "limit"; return 77; };
row[now] = turn();
console.log(row.id, row.limit, now);
// Getters and setters run.
const runs: string[] = [];
class Box { n = 1; w = 2; get twice(): number { runs.push("get"); return this.n * 2; } set twice(v: number) { runs.push("set"); this.n = v / 2; } }
const field = (box: Box, key: "n" | "w"): number => box[key];
const any = (box: Box, key: "n" | "twice"): number => box[key];
const set = (box: Box, key: "n" | "twice", v: number): void => { box[key] = v; };
const box = new Box();
console.log(field(box, "n"), field(box, "w"), any(box, "n"), any(box, "twice"));
set(box, "twice", 10); set(box, "n", box.n + 1);
console.log(box.n, any(box, "twice"), runs.join());
// An inherited field, an optional record.
class Wide extends Box { extra = "e"; }
const wide = (w: Wide | undefined, key: "n" | "extra"): string | number | undefined => w?.[key];
console.log(wide(new Wide(), "n"), wide(new Wide(), "extra"), wide(undefined, "n"));
// A setter behind a generic key, a compound write, one that throws, and one that is inherited.
function put<K extends keyof Box>(target: Box, key: K, value: Box[K]): void { target[key] = value; }
put(box, "twice", 8); put(box, "w", 3);
const more = (target: Wide, key: "n" | "twice"): void => { target[key] += 2; };
const wider = new Wide();
more(wider, "twice"); more(wider, "n");
console.log(box.n, box.w, wider.n);
class Guarded { level = 0; get top(): number { return this.level; } set top(v: number) { if (v > 9) throw new Error("too high"); this.level = v; } }
const raise = (on: Guarded, key: "level" | "top", v: number): string => { try { on[key] = v; return "ok"; } catch (error) { return (error as Error).message; } };
const guarded = new Guarded();
console.log(raise(guarded, "top", 4), raise(guarded, "top", 12), guarded.level, raise(guarded, "level", 20), guarded.level);
// A property with only a getter refuses the write.
class Sum { a = 1; b = 2; get total(): number { return this.a + this.b; } }
function change<K extends keyof Sum>(sum: Sum, key: K, value: Sum[K]): string { try { sum[key] = value; return "ok"; } catch (error) { return error instanceof TypeError ? error.message : "other"; } }
const sum = new Sum();
console.log(change(sum, "a", 5), change(sum, "total", 9), sum.total);
// An object held by two names, by a list and by another object is one object.
interface Cell { size: number; text: string }
const cell: Cell = { size: 1, text: "c" };
const cells: Cell[] = [cell];
const holder: { cell: Cell } = { cell };
function grow(of: Cell, key: "size", by: number): void { of[key] = of[key] + by; }
function name(of: Cell, key: "text" | "size", value: unknown): void { of[key] = value as never; }
grow(cells[0], "size", 4); name(holder.cell, "text", "held");
const seen: unknown = cell;
grow(seen as Cell, "size", 1);
console.log(cell.size, cell.text, JSON.stringify(seen), cells[0] === holder.cell);
// Keys of an interface that extends another, and a callback that a key names.
interface Base { id: number }
interface Named extends Base { title: string; show?: (by: number) => string }
const named: Named = { id: 1, title: "t" };
const get = (of: Named, key: "id" | "title"): number | string => of[key];
const hook = (of: Named, key: "show", by: (by: number) => string): void => { of[key] = by; };
hook(named, "show", (by) => "shown " + by);
console.log(get(named, "id"), get(named, "title"), named.show?.(3));
export {};
