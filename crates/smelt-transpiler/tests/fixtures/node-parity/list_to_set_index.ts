// List-backed sets keep first occurrences, SameValueZero, and aliasing.
function collect<T>(input: T[]): Set<T> {
  const values = new Set(input);
  return values;
}

const data: number[] = [1, -2, 1, 0, -0, -1, 3, 3];
const values = collect(data);
data[0] = 100;
console.log([...values].join(","), values.has(-3), values.has(2), values.has(3));
const alias = values;
alias.add(1);
console.log(alias.delete(-2), values.has(-2));
values.add(0.5);
alias.add(-2);
console.log([...values].join(","), values.has(0.5));

const other: number[] = [0, -0, NaN, 1.5, NaN, Infinity, -Infinity, 1.5];
const sparse = new Set(other);
console.log(sparse.size, sparse.has(NaN), sparse.has(-0), sparse.has(1), sparse.has(1.5));
const mixed: unknown[] = [1, "1", false, 1];
const distinct = collect(mixed);
console.log(distinct.size, distinct.has("1"), distinct.has(true));

function snapshot<T>(set: Set<T>): T[] {
  return [...set];
}
const saved = snapshot(values);
values.add(99);
console.log(saved.join(","), values.has(99));
console.log(snapshot(new Set([4, 3, 4])).join(","));
