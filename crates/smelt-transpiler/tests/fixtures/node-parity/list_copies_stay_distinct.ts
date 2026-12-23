// A list passed on, stored, returned or read back is the same list; a copy
// the source asks for (`[...xs]`, `xs.slice()`, `Array.from(xs)`, `concat`) is
// another one. Told apart by `===` and by changing one of the two.

type Box = { items: number[] };

const shared: number[] = [1, 2];
let current: number[] = shared;

function same(xs: number[]): number[] {
  const alias = xs;
  return alias;
}

function spread(xs: number[]): number[] {
  const copy = [...xs];
  return copy;
}

function sliced(xs: number[]): number[] {
  const copy = xs.slice();
  return copy;
}

function from(xs: number[]): number[] {
  return Array.from(xs);
}

function joined(xs: number[]): number[] {
  return xs.concat();
}

function chosen(flag: boolean, xs: number[], ys: number[]): number[] {
  const picked = flag ? xs : ys;
  return picked;
}

function chosenCopy(flag: boolean, xs: number[]): number[] {
  const picked = flag ? xs : [...xs];
  return picked;
}

function describe(name: string, original: number[], result: number[]): void {
  const before = original.length;
  result.push(9);
  const seen = original.length !== before;
  original.push(8);
  console.log(name, original === result, seen, original.join(), result.join());
}

describe("alias", ...pair(same));
describe("spread", ...pair(spread));
describe("slice", ...pair(sliced));
describe("from", ...pair(from));
describe("concat", ...pair(joined));

function pair(make: (xs: number[]) => number[]): [number[], number[]] {
  const original = [1, 2, 3];
  return [original, make(original)];
}

const left = [1];
const right = [2];
describe("chosen left", left, chosen(true, left, right));
describe("chosen right", left, chosen(false, left, right));
describe("chosen itself", left, chosenCopy(true, left));
describe("chosen copy", left, chosenCopy(false, left));

const box: Box = { items: shared };
const field = box.items;
describe("field", shared, field);
const fieldCopy = [...box.items];
describe("field copy", shared, fieldCopy);
describe("module binding", shared, current);
current = [...current];
describe("module binding copy", shared, current);

function nested(): void {
  const rows: number[][] = [[1], [2]];
  const outer = [...rows];
  console.log(outer === rows, outer[0] === rows[0]);
  rows[0].push(5);
  rows.push([3]);
  console.log(outer.length, rows.length, outer[0].join());
}
nested();

const generic = <T>(xs: T[]): T[] => xs;
const genericCopy = <T>(xs: T[]): T[] => [...xs];
describe("generic", left, generic(left));
describe("generic copy", left, genericCopy(left));

const empty: number[] = [];
const other: number[] = [];
describe("literals", empty, other);
