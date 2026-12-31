function put<V>(into: V[], value: V): void {
  into.push(value);
}
function first<T>(items: T[], i: number, says: (value: T) => string): string {
  const found: T[] = [];
  put(found, items[i]);
  for (const row of found) return row ? says(row) : "none";
  return "empty";
}
class Box<T> {
  held: T[] = [];
  add(value: T): void {
    this.held.push(value);
  }
}
function boxed<T>(items: T[], i: number, says: (value: T) => string): string {
  const box = new Box<T>();
  box.add(items[i]);
  const row = box.held[0];
  return row ? says(row) : "none";
}
const rows = [[1, 2], [3]];
console.log(first(rows, 0, (row) => String(row.length)), first(rows, 5, (row) => String(row.length)));
console.log(boxed(rows, 0, (row) => String(row.length)), boxed(rows, 5, (row) => String(row.length)));
export {};
type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
function kept<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): S | string {
  const found: T[] = [];
  put(found, items[i]);
  for (const row of found) return row ? (keep(row) ? row : "refused") : "none";
  return "empty";
}
console.log(kept(rows, 0, two), kept(rows, 5, two));
