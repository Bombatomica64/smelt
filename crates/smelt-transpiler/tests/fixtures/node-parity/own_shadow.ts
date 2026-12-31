type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
function shadow<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): S | string {
  const same = <T>(value: T): T => value;
  const row = same(items[i]);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("shadow", shadow(rows, 0, two));
console.log("shadow", shadow(rows, 5, two));
export {};
