// Records of a type parameter's values and dictionaries of them, in one list.
function join<T>(left: { v: T }[], right: Record<string, T>[]): Record<string, T>[] {
  return [...left, ...right];
}
console.log(JSON.stringify(join([{ v: 1 }], [{ w: 2 }])));
function other<T>(left: Record<string, T>[], right: { v: T }[]): Record<string, T>[] {
  return left.concat(right);
}
console.log(JSON.stringify(other([{ w: "x" }], [{ v: "y" }])));

// The items of the joined list are the objects of the two it was made from.
type Row = { v: number };
function joinRows(left: Row[], right: Record<string, number>[]): Record<string, number>[] {
  return [...left, ...right];
}
const row: Row = { v: 1 };
const dict: Record<string, number> = { w: 2 };
const all = joinRows([row], [dict]);
all[0].v = 5;
all[1].w = 6;
console.log(row.v, dict.w, all[0] === row);
const more = ([dict] as Record<string, number>[]).concat([row]);
more[1].v = 8;
console.log(row.v);
row.v = 11;
console.log(all[0].v, more[1].v);
