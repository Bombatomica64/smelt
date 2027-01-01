// A write at a key that names no field is kept where the object can hold it.
interface Row { id: number; name: string }
function mark(value: any): void { value.extra = 1; }
function set<K extends keyof Row>(row: Row, key: K, value: Row[K]): void { row[key] = value; }
const row: Row = { id: 1, name: "a" };
mark(row);
const keys = JSON.parse('["id","nope"]') as (keyof Row)[];
for (const key of keys) set(row, key, 5);
console.log(JSON.stringify(row));
const held = { row, rows: [row] };
for (const key of keys) {
  held.row[key as "id"] = 6;
  held.rows[0][key as "id"] = 7;
}
console.log(JSON.stringify(row), (row as any).nope);
const last = (row[keys[1] as "id"] = 8);
console.log(last, JSON.stringify(row), (row as any)[keys[1]]);
function read(row: Row, key: keyof Row): string | number | undefined { return row[key]; }
console.log(read(row, keys[0]), read(row, keys[1]));
try {
  row[keys[1] as "id"] = 9;
  console.log("kept", (row as any).nope);
} catch {
  console.log("threw");
}
export {};
