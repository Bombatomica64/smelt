let made = 0;
async function load(): Promise<{ items: number[] }> {
  made++;
  console.log("load", made);
  return { items: [] };
}
export const store = await load();
export function add(n: number): void {
  store.items.push(n);
}
add(1);
store.items.push(2);
add(3);
console.log(store.items.length, made);

// A private binding whose initializer waits, written by the module body and
// read by a function; another function has a local of the same name.
async function count(values: number[]): Promise<number> {
  let total = 0;
  for (const value of values) {
    total = total + value;
  }
  return total;
}
let total = await count([1, 2, 3]);
total = total + 1;
function show(): void {
  console.log("total", total);
}
show();
// Only the body reads `sum`; a function writes a local of that name.
function twice(n: number): number {
  let sum = n;
  sum = sum + n;
  return sum;
}
const sum = await count([4, 5]);
console.log(sum, twice(sum));
