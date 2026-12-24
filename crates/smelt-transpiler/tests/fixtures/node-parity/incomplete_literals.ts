function readA(value: Record<string, string>): string | undefined { return value.a; }
console.log(readA({} as { a: string }));
interface Opts { name: string; size: number }
const o = {} as Opts;
o.name = "n"; o.size = 2;
console.log(o);
const p = {} as { x: number; y: number };
p.x = 1;
console.log(p, p.x, Object.keys(p));
const acc = ["a", "b"].reduce((m, k) => { m[k] = k; return m; }, {} as { [k: string]: string });
console.log(acc);
interface Settings { name: string; size: number; tags: string[]; inner?: { a: number } }
function build(): Settings { const o = {} as Settings; o.name = "n"; o.size = 2; o.tags = ["t"]; o.tags.push("u"); return o; }
const b = build();
b.size += 1;
console.log(b);
function fill(o: Settings): void { o.name = "filled"; }
const part = { size: 1, tags: [] } as unknown as Settings;
const sized = { size: 4 } as Settings;
console.log(sized.size + 1, "name" in sized, Object.keys(sized), JSON.stringify(sized));
const whole = { name: "w", size: 1, tags: [] } as Settings;
fill(whole);
console.log(whole.name);
const list = {} as { items: number[]; total: number };
list.items = []; list.items.push(3); list.total = list.items.length;
console.log(list);
function size(o: Opts): number { return o.size; }
let threw = false;
try { console.log(size({ size: 3, name: "x" } as Opts)); } catch { threw = true; }
class Holder { opts: Opts; constructor(o: Opts) { this.opts = o; } }
const h = new Holder({ name: "a", size: 1 } as unknown as Opts);
console.log(h.opts, threw);
let later = { name: "z" } as Partial<Opts>;
later = { size: 1 };
console.log(later);
const many = [{ name: "q", size: 2 } as Opts, { name: "r", size: 3 }];
console.log(many.map(size).join());
function keysOf(record: Record<string, number>): string { record.z = 9; return Object.keys(record).join() + JSON.stringify(record); }
console.log(keysOf({} as { a: number }), keysOf({ a: 1 } as { a: number; b: number }));
const partial: Record<string, number> = { b: 2 } as { a: number; b: number };
console.log(partial, partial["a"] ?? "none");
