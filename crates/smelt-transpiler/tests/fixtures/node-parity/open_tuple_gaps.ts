// `[...T]` says nothing of how many elements there are: past the last is `undefined`.
type Columns<K extends unknown[]> = { [I in keyof K]: Array<K[I]> };
function unzip<T extends unknown[]>(rows: ReadonlyArray<[...T]>): Columns<T> {
  let width = 0;
  for (let i = 0; i < rows.length; i++) {
    if (rows[i].length > width) width = rows[i].length;
  }
  const columns = new Array(width) as Columns<T>;
  for (let i = 0; i < width; i++) {
    columns[i] = new Array(rows.length);
    for (let j = 0; j < rows.length; j++) columns[i][j] = rows[j][i];
  }
  return columns;
}
// @ts-expect-error The rows are not of one length.
const uneven = unzip([["a", 1, true, 32, 100], ["b", 2, false]]);
console.log(uneven, uneven.length);
console.log(unzip([["a", 1], ["b", 2]]));
// @ts-expect-error The rows are not of one length.
const words = unzip([["a", "b"], ["c"]]);
const second = (words as unknown[][])[1];
console.log(words, second.map((word) => word === undefined));
function last<T extends unknown[]>(row: readonly [...T], at: number): unknown {
  return row[at];
}
console.log(last(["x", 1], 1), last(["x", 1], 5), last(["x"], 1));
// The rows of a list of lists are the lists of `...T`, of any length each.
const loose = [["a", 1, true, 32], ["b", 2, false]];
console.log(unzip(loose));
