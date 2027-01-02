// A key from JSON that may name no property, where the read has room for `undefined`.
interface Row { id: number; name: string; note?: string }
function read(row: Row, key: keyof Row): string | number | undefined { return row[key]; }
function column<T, K extends keyof T>(rows: readonly T[], key: K): T[K][] { return rows.map((row) => row[key]); }
function put(row: Row, key: keyof Row, value: string | number): void { (row as Record<keyof Row, string | number>)[key] = value; }
const rows: Row[] = [{ id: 2, name: "b" }, { id: 1, name: "a", note: "x" }];
const asked = JSON.parse('["nope","id","note"]') as (keyof Row)[];
for (const key of asked) console.log(key, read(rows[0], key), read(rows[1], key), column(rows, key)[1]);
console.log(read(rows[0], asked[0]) === undefined, typeof column(rows, asked[0])[0]);
// The same through a getter, which runs once for each read.
let ran = 0;
class Meter { low = 1; note?: string; get high(): number { ran += 1; return this.low + 10; } }
const measure = (meter: Meter | undefined, key: keyof Meter): string | number | undefined => meter?.[key];
const names = JSON.parse('["low","high","note","nope"]') as (keyof Meter)[];
console.log(names.map((key) => String(measure(new Meter(), key))).join(), ran, measure(undefined, names[0]));
