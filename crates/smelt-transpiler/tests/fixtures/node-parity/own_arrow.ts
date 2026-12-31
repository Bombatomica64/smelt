type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
function arrow<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): S | string {
  const same = <V>(value: V): V => value;
  const row = same(items[i]);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("arrow", arrow(rows, 0, two));
console.log("arrow", arrow(rows, 5, two));
export {};
