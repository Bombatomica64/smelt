// A dictionary of functions in a program that sees a `Map` and a list of functions at
// wider types, but never the dictionary.
type Step = (value: number) => number;
type Table = Record<string, Step>;

const steps: Table = { double: (value) => value * 2 };
const tables: Table[] = [steps];

function fill(wide: Map<string, unknown>): void {
  wide.set("b", 2);
}
function extend(wide: unknown[]): number {
  wide.push((value: number) => value * 10);
  return wide.length;
}
const counts = new Map<string, number>([["a", 1]]);
fill(counts);
const handlers: Step[] = [(value) => value];
console.log(extend(handlers), counts.size, counts.get("b"));

tables[0].triple = (value) => value * 3;
let sum = 0;
for (const table of tables) for (const name in table) sum += table[name](4);
for (const handler of handlers) sum += handler(1);
console.log(sum, Object.keys(steps).length);
