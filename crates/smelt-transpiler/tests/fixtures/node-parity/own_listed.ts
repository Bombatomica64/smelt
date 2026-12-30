type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
function listed<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): S | string {
  const put = <V>(into: V[], value: V): void => { into.push(value); };
  const found: T[] = [];
  put(found, items[i]);
  for (const row of found) {
    if (row) return keep(row) ? row : "refused";
    return "none";
  }
  return "empty";
}
console.log("listed", listed(rows, 0, two));
console.log("listed", listed(rows, 5, two));
export {};
