function at<T>(items: T[], i: number): T { return items[i]; }
function through<T>(items: T[], i: number): T { const found = at(items, i); return found; }
function helped<T, S extends T>(items: T[], i: number, keep: (value: T) => value is S): S | string {
  const row = at(items, i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
function deep<T, S extends T>(items: T[], i: number, keep: (value: T) => value is S): S | string {
  const row = through(items, i);
  return row ? (keep(row) ? row : "refused") : "none";
}
function direct<T, S extends T>(items: T[], i: number, keep: (value: T) => value is S): S | string {
  const get = (n: number): T => { const it = items[n]; return it; };
  if (!get(i)) return "none";
  return keep(get(i)) ? (get(i) as S) : "refused";
}
function compared<T, S extends T>(items: T[], i: number, keep: (value: T) => value is S): S | string {
  const get = (n: number): T => items[n];
  const row = get(i);
  if (row === undefined) return "none";
  return keep(row) ? row : "refused";
}
function kept<T, S extends T>(items: T[], keep: (value: T) => value is S): S | string {
  let best: T;
  items.forEach((item) => { if (keep(item)) best = item; });
  return best! === undefined ? "none" : (best! as S);
}
const two = (value: number[]): value is [number, number] => value.length === 2;
const big = (value: number): value is 9 => value > 5;
const rows = [[1, 2], [3]];
console.log(helped(rows, 0, two), helped(rows, 1, two), helped(rows, 5, two), helped([9], 3, big));
console.log(deep(rows, 0, two), deep(rows, 5, two));
console.log(direct(rows, 0, two), direct(rows, 5, two));
console.log(compared(rows, 0, two), compared(rows, 5, two), compared([0, 9], 0, big), compared([0, 9], 4, big));
console.log(kept(rows, two), kept([[1]], two), kept([1, 9], big), kept([1], big));
// These keep their type parameter in Rust where nothing asks for the absence.
function found<T>(items: T[], keep: (value: T) => boolean): boolean {
  let best: T;
  for (const item of items) if (keep(item)) best = item;
  return best! !== undefined;
}
function chosen<T>(items: T[], first: boolean): T {
  let one: T;
  if (first) one = items[0]; else one = items[1];
  return one;
}
console.log(found([1, 9], (n) => n > 5), found([1], (n) => n > 5), found(["", "b"], (s) => s === ""), found(["b"], (s) => s === ""));
console.log(chosen([1, 2], true), chosen(["a", "b"], false));
function unset(from: number[][]): string { let row: number[]; for (const it of from) row = it; return row! ? "some" : "none"; }
function visited(from: number[]): number { let sum = 0; for (const it of from) sum += it!; return sum; }
console.log(unset(rows), unset([]), visited([1, 2]));
function later<T, S extends T>(items: T[], i: number, keep: (value: T) => value is S): () => S | string {
  const get = (n: number): T => items[n];
  return () => {
    const row = get(i);
    if (row) return keep(row) ? row : "refused";
    return "none";
  };
}
console.log(later(rows, 0, two)(), later(rows, 1, two)(), later(rows, 7, two)());
