// A key from JSON given to a generic function: the name of a field, of one of another
// type, or of none.
interface Sale { id: number; name: string; qty: number; note?: string }
const sales: Sale[] = [{ id: 1, name: "a", qty: 5 }, { id: 2, name: "b", qty: 7, note: "x" }];
function column<T, K extends keyof T>(rows: readonly T[], key: K): T[K][] { return rows.map((row) => row[key]); }
function pluck<T, K extends keyof T>(row: T, key: K): T[K] { return row[key]; }
function swap<T, K extends keyof T>(row: T, key: K, value: T[K]): void { row[key] = value; }
function pair<T, K extends keyof T, L extends keyof T>(row: T, first: K, second: L): string {
  return `${String(row[first])}-${String(row[second])}`;
}
console.log(column(sales, "note"), pluck(sales[1], "note"), pair(sales[0], "id", "name"));
const keys = JSON.parse('["note","qty","nope"]') as "note"[];
for (const key of keys) {
  // `qty` is a number, and the call says `string | undefined`: Smelt throws there.
  if (String(key) !== "qty") console.log(key, pluck(sales[0], key) === undefined);
  console.log(pair(sales[1], key, "id"), pair(sales[1], "id", key), pair(sales[1], key, key));
}
// Inside a `try`, and with a use of the result after it.
function first(key: "qty"): string {
  try {
    const all = column(sales, key);
    return `${key}: ${all.length}`;
  } catch (error) {
    return String(error);
  }
}
console.log(first("qty"), first(JSON.parse('"id"') as "qty"));
for (const key of keys) swap(sales[0], key, "new");
console.log(JSON.stringify(sales[0]));
export {};
