export {};
// `?.` before a method that formats a number answers `undefined` for an absent one.
function show(n: number | undefined): void {
  console.log(n?.toFixed(2), n?.toPrecision(3), n?.toExponential(), n?.toLocaleString("en-US"));
}
show(1234.5);
show(undefined);
function either(n: number | null | undefined): string {
  return n?.toFixed(1) ?? "none";
}
console.log(either(2), either(null), either(undefined));
// The argument is not evaluated for an absent number.
let asked = 0;
function digits(): number { asked += 1; return 1; }
interface Row { price?: number }
const rows: Row[] = [{ price: 3 }, {}];
for (const row of rows) console.log(row.price?.toFixed(digits()));
console.log(asked);
// The chain ends where the number is absent.
console.log(rows.map((row) => row.price?.toFixed(2).length));
const prices = new Map<string, number>([["tea", 2.25]]);
console.log(prices.get("tea")?.toFixed(1), prices.get("milk")?.toFixed(1));
