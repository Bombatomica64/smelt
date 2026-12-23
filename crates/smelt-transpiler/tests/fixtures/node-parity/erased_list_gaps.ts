// The slots a larger `length`, a store past the end or a new list leaves empty hold
// `undefined` wherever the element type is erased or generic.
export {};
// Counts the elements that are `undefined`.
function gaps(items: readonly unknown[]): number {
  let count = 0;
  for (const item of items) if (item === undefined) count++;
  return count;
}
function show(label: string, ...values: unknown[]): void { console.log(label, ...values); }

function widen<T>(items: T[], n: number): number {
  items.length = n;
  let missing = 0;
  for (const item of items) { if (item === undefined) { missing++; } }
  return missing;
}
function put<T>(items: T[], at: number, x: T): number {
  items[at] = x;
  let missing = 0;
  for (const item of items) { if (item === undefined) { missing++; } }
  return missing;
}
show("length", widen(["a"], 3), widen([1], 3), widen([true], 2), widen([{ k: 1 }], 4));
function repeatFirst<T>(items: T[], at: number): number {
  items[at] = items[0];
  let missing = 0;
  for (const item of items) { if (item === undefined) { missing++; } }
  return missing;
}
show("repeated", repeatFirst(["a"], 3), repeatFirst([1], 3), repeatFirst([{ k: 1 }], 3));
show("store", put(["a"], 3, "b"), put([1], 3, 2), put([true], 2, false), put([{ k: 1 }], 3, { k: 2 }));

function putObject<T extends object>(items: T[], at: number, x: any): number { items[at] = x; let c = 0; for (const o of items) if (o === undefined) c++; return c; }
function putEither<T, U>(items: (T | U)[], at: number, x: U): number { items[at] = x; let c = 0; for (const o of items) if (o === undefined) c++; return c; }
function widenInner<T>(items: T[][], n: number): number { items[0].length = n; let c = 0; for (const o of items[0]) if (o === undefined) c++; return c; }
show("erased store", putObject([{ k: 1 }], 3, { k: 2 }), putEither<string, number>(["a"], 3, 1), widenInner([["a"]], 3));

// New lists.
function made<T>(n: number, x: T): number { const out = new Array<T>(n); out.push(x); let c = 0; for (const o of out) if (o === undefined) c++; return c; }
function madeFrom<T>(n: number, x: T): number { const out: T[] = Array.from({ length: n }); out.push(x); let c = 0; for (const o of out) if (o === undefined) c++; return c; }
function spliced<T>(items: T[], at: number, x: T): number { items.splice(at, 0, x); let c = 0; for (const o of items) if (o === undefined) c++; return c * 10 + items.length; }
show("new", made(2, "a"), made(2, 1), madeFrom(2, "a"), madeFrom(2, 1), spliced(["a"], 5, "b"));

// A union with no common form, `unknown`, and an indexed access.
function widenEither<T>(items: (T | string)[], n: number): number { items.length = n; let c = 0; for (const o of items) if (o === undefined) c++; return c; }
function widenKeys<T, K extends keyof T>(items: T[K][], n: number, x: T[K]): number { items[n] = x; let c = 0; for (const o of items) if (o === undefined) c++; return c; }
function widenOptional<T>(items: (T | undefined)[], n: number): number { items.length = n; let c = 0; for (const o of items) if (o === undefined) c++; return c; }
function widenNullable<T>(items: (T | null)[], n: number): string { items.length = n; let u = 0; let z = 0; for (const o of items) { if (o === undefined) u++; if (o === null) z++; } return `${u} ${z}`; }
const loose: unknown[] = ["a"]; loose[3] = 1; loose.length = 6;
show("forms", widenEither<number>([1, "b"], 4), widenKeys<{ a: string }, "a">(["x"], 3, "y"), widenOptional(["a", undefined], 4), widenNullable<string>(["a", null], 4), gaps(loose));

// A class field, from a method.
class Slots<T> {
  items: T[] = [];
  put(at: number, x: T): this { this.items[at] = x; return this; }
  grow(n: number): this { this.items.length = n; return this; }
  missing(): number { let c = 0; for (const o of this.items) if (o === undefined) c++; return c; }
}
show("field", new Slots<string>().put(2, "a").missing(), new Slots<number>().put(2, 1).grow(5).missing(), new Slots<{ k: number }>().grow(2).missing());

// The same list afterwards, and an omitted argument.
const words = ["a"]; widen(words, 3); show("after", words.length, words[0]);
function rest<T>(first: T, second?: T): boolean { return second === undefined; }
show("omitted", rest("a"), rest(1), rest(1, 2));
