// `T[K]` in a generic function is the type of the field that the call names.
interface Sale { id: number; name: string; qty: number; note?: string }
interface Town { name: string; people: number; id: string }
const sales: Sale[] = [{ id: 1, name: "a", qty: 5 }, { id: 2, name: "b", qty: 7, note: "x" }];
const towns: Town[] = [{ name: "Rome", people: 3, id: "r" }, { name: "Pisa", people: 1, id: "p" }];
function column<T, K extends keyof T>(rows: readonly T[], key: K): T[K][] { return rows.map((row) => row[key]); }
function pluck<T, K extends keyof T>(row: T, key: K): T[K] { return row[key]; }
function swap<T, K extends keyof T>(row: T, key: K, value: T[K]): T[K] {
  const old = row[key];
  row[key] = value;
  return old;
}
function sum(list: number[]): number {
  let all = 0;
  for (const one of list) all += one;
  return all;
}
console.log(sum(column(sales, "qty")), sum(column(sales, "id")), column(sales, "name").join(), column(sales, "note"));
console.log(sum(column(towns, "people")), column(towns, "id").join(), column(towns, "name").join());
console.log(pluck(sales[0], "qty") + 1, pluck(sales[1], "name").length, pluck(towns[0], "id").toUpperCase());
console.log(swap(sales[0], "qty", 9), sales[0].qty, swap(sales[0], "name", "z"), sales[0].name);
// A key of two types: the read has the union of both.
const either: "qty" | "name" = sales.length > 1 ? "name" : "qty";
console.log(column(sales, either));
// A list of names.
const shown: (keyof Sale)[] = ["qty", "name"];
for (const key of shown) console.log(key, sales.map((sale) => sale[key]).join());
export {};
