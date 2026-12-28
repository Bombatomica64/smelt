// A body that puts another type where its signature says a type parameter.
interface Bin { size: number }
function spread<T, D extends number = 1>(rows: readonly T[], depth = 1 as D): Array<FlatArray<T[], D>> {
  const out: Array<FlatArray<T[], D>> = [];
  const levels = Math.floor(depth);
  const walk = (part: readonly T[], at: number) => {
    for (let i = 0; i < part.length; i++) {
      const item = part[i];
      if (Array.isArray(item) && at < levels) walk(item, at + 1);
      else out.push(item as FlatArray<T[], D>);
    }
  };
  walk(rows, 0);
  return out;
}
function* steps<T = number>(from: number, to?: number, value: T | ((i: number) => T) = i => i as T, by: number = 1): Generator<T> {
  const make = typeof value === "function" ? (value as (i: number) => T) : () => value;
  const first = to ? from : 0;
  const last = to ?? from;
  for (let i = first; i <= last; i += by) { yield make(i); if (i + by > last) break; }
}
const bins: Bin[][] = [[{ size: 1 }], [{ size: 2 }, { size: 3 }]];
const flat = spread(bins);
console.log(flat.length, flat[2].size, spread([1, [2, [3]]]).length);
console.log([...steps(3)].join(), [...steps(0, 2, "y")].join(), [...steps(1, 5, (i) => ({ size: i }), 2)].map((b) => b.size).join());
