// What a generic function answers where its declared result excludes part of a
// type parameter: at a call it is the part the checker says.
type Shape = { kind: "sq"; s: number } | { kind: "ci"; r: number };
type Rest<T, S> = T extends S ? never : T;

function parts<T, S extends T>(data: readonly T[], test: (v: T) => v is S): [S[], Exclude<T, S>[]] {
  const yes: S[] = [];
  const no: Exclude<T, S>[] = [];
  for (const item of data) { if (test(item)) yes.push(item); else no.push(item as Exclude<T, S>); }
  return [yes, no];
}
function reject<T, S extends T>(data: readonly T[], test: (v: T) => v is S): Rest<T, S>[] {
  return data.filter((item) => !test(item)) as Rest<T, S>[];
}
function grouped<T, S extends T>(data: readonly T[], test: (v: T) => v is S): { kept: S[]; left: Exclude<T, S>[] } {
  const [kept, left] = parts(data, test);
  return { kept, left };
}
function firstLeft<T, S extends T>(data: readonly T[], test: (v: T) => v is S): Exclude<T, S> | undefined {
  for (const item of data) if (!test(item)) return item as Exclude<T, S>;
  return undefined;
}

const isText = (v: string | number): v is string => typeof v === "string";
const isSquare = (v: Shape): v is Extract<Shape, { kind: "sq" }> => v.kind === "sq";
const mixed: (string | number)[] = ["a", 1, "b", 2];
const shapes: Shape[] = [{ kind: "sq", s: 2 }, { kind: "ci", r: 1 }, { kind: "sq", s: 3 }];

const [texts, numbers] = parts(mixed, isText);
console.log(texts.join("+"), numbers.reduce((a, b) => a + b, 0), numbers[0] + numbers[1]);
const [squares, circles] = parts(shapes, isSquare);
console.log(squares.reduce((n, v) => n + v.s, 0), circles.map((v) => v.r), circles[0] === shapes[1]);
circles[0].r = 7;
console.log(JSON.stringify(shapes[1]));

console.log(reject(mixed, isText).reduce((a, b) => a + b, 0), reject(shapes, isSquare)[0].r);
const both = grouped(mixed, isText);
console.log(both.kept.length, both.left[0] + both.left[1]);
const left = firstLeft(mixed, isText);
console.log(left === undefined ? "none" : left + 1, firstLeft(["x"] as (string | number)[], isText));

// The same behind a promise, and in an object type with a name.
interface Halves<A, B> { kept: A[]; left: B[] }
async function later<T, S extends T>(data: readonly T[], test: (v: T) => v is S): Promise<{ left: Exclude<T, S>[] }> {
  const [, left] = parts(data, test);
  return { left };
}
function halves<T, S extends T>(data: readonly T[], test: (v: T) => v is S): Halves<S, Exclude<T, S>> {
  const [kept, left] = parts(data, test);
  return { kept, left };
}
const half = halves(mixed, isText);
console.log(half.kept[0] + half.kept[1], half.left[0] + half.left[1]);
later(mixed, isText).then((late) => console.log(late.left[0] + late.left[1]));

// An overload that promises more than the body it stands for says.
function promised<T, S extends T>(data: readonly T[], test: (v: T) => v is S): [S[], Exclude<T, S>[]];
function promised<T>(data: readonly T[], test: (v: T) => boolean): [T[], T[]];
function promised<T>(data: readonly T[], test: (v: T) => boolean): [T[], T[]] {
  const answer: [T[], T[]] = [[], []];
  for (const item of data) { if (test(item)) answer[0].push(item); else answer[1].push(item); }
  return answer;
}
const [first, second] = promised(mixed, isText);
console.log(first.join("+"), second[0] + second[1]);

// The test comes first, and the function it answers takes the list.
function split<T, S extends T>(test: (v: T) => v is S): (data: readonly T[]) => [S[], Exclude<T, S>[]] {
  return (data) => parts(data, test);
}
const [words, amounts] = split(isText)(mixed);
console.log(words.join("+"), amounts[0] + amounts[1]);
const [boxes, rounds] = split(isSquare)(shapes);
console.log(boxes[1].s, rounds[0].r, rounds[0] === shapes[1]);
