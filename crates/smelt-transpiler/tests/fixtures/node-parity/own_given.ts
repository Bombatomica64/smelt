type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
function given<T, S extends T>(items: T[], i: number, same: <V>(value: V) => V, keep: Keep<T, S>): S | string {
  const row = same(items[i]);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("given", given(rows, 0, (value) => value, two));
console.log("given", given(rows, 5, (value) => value, two));
export {};
