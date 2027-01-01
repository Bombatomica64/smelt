// One function called with two record types has a body for each, and one that builds an
// object key by key has none.
interface Sale { id: number; region: string; qty: number }
interface Person { name: string; city: string; age: number }

function countBy<T>(rows: T[], key: keyof T): Map<string, number> {
  const counts = new Map<string, number>();
  for (const row of rows) {
    const name = String(row[key]);
    counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  return counts;
}
function sortRows<T>(rows: readonly T[], key: keyof T): T[] {
  return [...rows].sort((a, b) => (a[key] < b[key] ? -1 : a[key] > b[key] ? 1 : 0));
}
function only<T extends object>(row: T, keys: (keyof T)[]): Partial<T> {
  const out: Partial<T> = {};
  for (const key of keys) out[key] = row[key];
  return out;
}

const sales: Sale[] = [
  { id: 3, region: "north", qty: 4 },
  { id: 1, region: "south", qty: 4 },
  { id: 2, region: "north", qty: 1 },
];
const people: Person[] = [
  { name: "Cy", city: "Rome", age: 31 },
  { name: "Al", city: "Oslo", age: 9 },
  { name: "Bo", city: "Rome", age: 100 },
];
function main(): void {
  console.log(JSON.stringify([...countBy(sales, "region")]), JSON.stringify([...countBy(sales, "qty")]));
  console.log(JSON.stringify([...countBy(people, "city")]));
  console.log(sortRows(sales, "id").map((row) => row.id).join(), sortRows(sales, "qty").map((row) => row.id).join());
  console.log(sortRows(people, "name").map((row) => row.name).join(), sortRows(people, "age").map((row) => row.age).join());
  console.log(JSON.stringify(only(sales[0], ["id", "qty"])), JSON.stringify(only(people[1], ["name"])));
  const sorted = sortRows(people, "city");
  sorted[0].age++;
  console.log(people[1].age, sorted.length, people[0] === sorted[1]);
}
main();
