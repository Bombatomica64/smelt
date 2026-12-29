export {};

// An item of type `T` may be an array: `flat` opens it, to a depth only the call knows.
function byDepth<T, D extends number = 1>(items: readonly T[], depth: D = 1 as D): unknown {
  return items.flat(depth);
}
console.log(JSON.stringify(byDepth([[1, 2], [3]])));
console.log(JSON.stringify(byDepth([[1, [2, [3]]], [4]], 2)));
console.log(JSON.stringify(byDepth([[1, [2, [3]]], [4]], Infinity)));
console.log(JSON.stringify(byDepth([[1], [2]], 0)));

function once<T>(items: T[]): unknown[] {
  return items.flat();
}
console.log(once([["a", "b"], ["c"]]).length, once(["ab", "c"]).join("|"));
console.log(once<number | number[]>([1, [2, 3], []]).join("|"));

// An item that is no array stays the same object.
class Point { constructor(public x: number) {} }
const point = new Point(1);
const kept = once([[point], [new Point(5)]]) as Point[];
point.x = 2;
console.log(kept[0] === point, kept.map((item) => item.x).join("|"));

// The bound names the item type.
function sum<T extends number[]>(rows: T[]): number {
  let total = 0;
  for (const value of rows.flat()) total += value;
  return total;
}
console.log(sum([[1, 2], [3]]));
