// One array seen at two element types: a list of records where a list of
// dictionaries is asked for, and the other way round. Whatever either name
// changes, the other shows.
function operations(): void {
  function show(rows: { a: number }[]): string { return rows.map((row) => String(row.a)).join(","); }
  function add(items: Record<string, number>[]): void { items.push({ a: 9 }); }
  function drop(items: Record<string, number>[]): void { items.pop(); }
  function cut(items: Record<string, number>[]): number { return items.splice(1, 1, { a: 20 }, { a: 21 }).length; }
  function order(items: Record<string, number>[]): void { items.sort((x, y) => (y["a"] ?? 0) - (x["a"] ?? 0)); }
  function shorten(items: Record<string, number>[]): void { items.length = 2; }
  function put(items: Record<string, number>[]): void { items[0] = { a: 77 }; }
  function front(items: Record<string, number>[]): void { items.unshift({ a: 1 }); }
  function flip(items: Record<string, number>[]): void { items.reverse(); }
  function first(items: Record<string, number>[]): void { items.shift(); }
  const rows: { a: number }[] = [{ a: 3 }, { a: 5 }, { a: 4 }];
  add(rows); console.log(show(rows), rows.length);
  drop(rows); console.log(show(rows));
  console.log(cut(rows), show(rows));
  order(rows); console.log(show(rows));
  shorten(rows); console.log(show(rows));
  put(rows); console.log(show(rows));
  front(rows); console.log(show(rows));
  flip(rows); console.log(show(rows));
  first(rows); console.log(show(rows));
}
operations();

function kept(): void {
  class Box { items: Record<string, number>[]; constructor(items: Record<string, number>[]) { this.items = items; } add(n: number): void { this.items.push({ a: n }); } }
  const rows: { a: number }[] = [{ a: 1 }];
  const box = new Box(rows);
  box.add(2); rows.push({ a: 3 }); box.add(4);
  console.log(rows.map((r) => r.a).join(","), box.items.length, box.items === rows);
  const last = rows[3];
  box.items[3]["a"] = 40;
  console.log(last.a, rows.indexOf(last));
  function same(items: Record<string, number>[]): Record<string, number>[] { items.push({ a: 5 }); return items; }
  const back = same(rows); back.push({ a: 6 });
  console.log(rows.length, rows[5].a);
}
kept();

function nested(): void {
  function add(o: { items: Record<string, number>[] }): void { o.items.push({ a: 9 }); }
  function nest(o: Record<string, number>[][]): void { o[0].push({ a: 7 }); o.push([{ a: 1 }]); }
  function opt(items?: Record<string, number>[]): void { items?.push({ a: 5 }); }
  const rows: { a: number }[] = [{ a: 1 }];
  add({ items: rows }); opt(rows); console.log(rows.length);
  const grid: { a: number }[][] = [rows];
  nest(grid); console.log(rows.length, grid.length, grid[1][0].a);
}
nested();

function backwards(): void {
  function add(items: { a: number }[]): void { items.push({ a: 9 }); items.sort((x, y) => y.a - x.a); }
  const rows = [{ a: 1 }] as Record<string, number>[] as { a: number }[];
  const d: Record<string, number>[] = [{ a: 1 }, { a: 3 }];
  add(d as { a: number }[]); add(rows); console.log(d.map((r) => r["a"]).join(","), rows.length);
}
backwards();

function loops(): void {
  type Row = { a: number };
  function tail(items: Record<string, number>[], n: number): number { for (let i = 0; i < n; i++) items.push({ a: i }); return items.length; }
  const rows: Row[] = [];
  let total = 0;
  for (let k = 0; k < 3; k++) { total += tail(rows, 1000); rows.push({ a: k }); }
  let sum = 0; for (const row of rows) sum += row.a;
  console.log(total, rows.length, sum);
  let each = 0;
  function visit(items: Record<string, number>[]): void { items.forEach((item, i) => { if (i < 3) { rows.push({ a: 100 + i }); each += item["a"]; } }); }
  visit(rows); console.log(each, rows.length, rows[rows.length - 1].a);
}
loops();

function stored(): void {
  type Row = { a: number };
  function grow(items: Record<string, number>[]): void { items.push({ a: 2 }); }
  function run(): number { const rows: Row[] = []; rows.push({ a: 1 }); grow(rows); rows.push({ a: 3 }); let s = 0; for (const r of rows) s = s * 10 + r.a; return s; }
  class Table { rows: Row[] = []; fill(): number { grow(this.rows); grow(this.rows); return this.rows.length; } }
  const table = new Table(); console.log(run(), table.fill(), table.rows[1].a);
  class Store { kept: Record<string, number>[] = []; keep(items: Record<string, number>[]): void { this.kept = items; } }
  const store = new Store();
  const mine: Row[] = [{ a: 1 }]; store.keep(mine); mine.push({ a: 7 }); store.kept.push({ a: 8 });
  console.log(store.kept.length, store.kept[1]["a"], mine[2].a, store.kept === mine);
  function maybe(items: Record<string, number>[] | null): void { if (items) items.length = 0; }
  maybe(mine); console.log(mine.length, store.kept.length);
}
stored();

function throughUnknown(): void {
  function add(items: unknown[]): void { items.push({ a: 9 }); }
  function through(items: Record<string, number>[]): void { items.push({ a: 8 }); add(items); items.push({ a: 10 }); }
  const rows: { a: number }[] = [{ a: 1 }];
  through(rows); console.log(rows.map((r) => r.a).join(","));
  add(rows); through(rows); console.log(rows.map((r) => r.a).join(","));
}
throughUnknown();

function mixedValues(): void {
  type Row = { a: number; b: string };
  function add(items: Record<string, unknown>[]): void { items.push({ a: 9, b: "n" }); items.sort((x, y) => Number(y["a"]) - Number(x["a"])); items[1]["b"] = "w"; }
  function drop(items: Record<string, unknown>[]): Record<string, unknown> | undefined { return items.pop(); }
  const rows: Row[] = [{ a: 1, b: "x" }, { a: 4, b: "y" }];
  const [one, four] = rows;
  add(rows); console.log(JSON.stringify(rows), rows[2] === one, rows[1] === four, four.b);
  console.log(drop(rows) === one, rows.length);
  rows.length = 1; add(rows); console.log(JSON.stringify(rows));
  const nested: { rows: Row[] } = { rows };
  function inside(o: { rows: Record<string, unknown>[] }): void { o.rows.splice(0, 1); }
  inside(nested); console.log(rows.length, nested.rows.length);
}
mixedValues();

// The same through module bindings.
type Row = { a: number };
const rows: Row[] = [{ a: 1 }];
function add(items: Record<string, number>[]): void {
  items.push({ a: 3 });
  items[0].a = 9;
}
add(rows);
console.log(rows.length, rows[0].a);
