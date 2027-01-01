// A function whose calls are typed without its body: what it reads by the key is not in
// its signature.
interface Sale { id: number; qty: number; price: number }
interface Visit { page: string; seconds: number; bounced: boolean; from?: string }

function total<T>(rows: T[], key: keyof T): number {
  let sum = 0;
  for (const row of rows) sum += Number(row[key]);
  return sum;
}
function filled<T>(rows: readonly T[], ...keys: (keyof T)[]): number {
  let count = 0;
  for (const row of rows) for (const key of keys) if (row[key] !== undefined) count++;
  return count;
}
function copyField<T>(from: T, to: T, key: keyof T): void {
  to[key] = from[key];
}
function longest<T, K extends keyof T>(rows: T[], key: K): number {
  return rows.reduce((most, row) => Math.max(most, String(row[key]).length), 0);
}

const sales: Sale[] = [{ id: 1, qty: 2, price: 9.5 }, { id: 2, qty: 5, price: 1.25 }];
const visits: Visit[] = [
  { page: "/", seconds: 3, bounced: true },
  { page: "/cart", seconds: 40, bounced: false, from: "/" },
];
function typed(): void {
  console.log(total(sales, "qty"), total(sales, "price"), total([] as Sale[], "id"));
  console.log(total(visits, "seconds"), total(visits, "bounced"), total(visits, "page"), total(visits, "from"));
  console.log(filled(visits, "page", "from"), filled(sales, "id"), filled(sales));
  console.log(longest(visits, "page"), longest(visits, "from"), longest(sales, "price"));
}
typed();

function copies(): void {
  const [first, second] = visits;
  copyField(second, first, "page");
  copyField(first, second, "from");
  copyField(sales[1], sales[0], "price");
  console.log(JSON.stringify(visits), "from" in second, JSON.stringify(sales));
}
copies();

// The key is known when the program runs.
function fromJson(): void {
  for (const text of ['"qty"', '"price"', '"none"']) {
    const key = JSON.parse(text) as keyof Sale;
    console.log(text, total(sales, key), longest(sales, key));
  }
}
fromJson();

// The object under the key runs code.
class Meter {
  reads = 0;
  constructor(public start: number) {}
  get level(): number { this.reads++; return this.start + this.reads; }
}
const meters = [new Meter(10), new Meter(20)];
console.log(total(meters, "level"), total(meters, "level"), total(meters, "reads"));
