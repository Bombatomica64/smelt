// Number(x) of every type
const list: number[] = [5];
const none: undefined = undefined;
const nil: null = null;
const f = (a: number): number => a;
function maybeList(n: number): number[] | undefined { return n > 0 ? [n] : undefined; }
function maybeNullList(n: number): number[] | null { return n > 0 ? [n] : null; }
function maybeDate(n: number): Date | undefined { return n > 0 ? new Date(n) : undefined; }
function maybeRecord(n: number): Record<string, number> | undefined { return n > 0 ? { a: n } : undefined; }
function maybeFn(n: number): (() => void) | null { return n > 0 ? () => {} : null; }
function union(n: number): string | number | boolean { return n === 0 ? "12" : n === 1 ? 7 : true; }
function listUnion(n: number): number[] | string { return n === 0 ? [9] : "8"; }
function deep(n: number): number | null | undefined { return n === 0 ? null : n === 1 ? undefined : n; }
console.log(Number(none), Number(nil), Number(f));
console.log(Number(list), Number([]), Number([1, 2]));
console.log(Number(maybeList(3)), Number(maybeList(0)), Number(maybeNullList(0)), Number(maybeNullList(4)));
console.log(Number(maybeDate(8)), Number(maybeDate(0)));
console.log(Number(maybeRecord(1)), Number(maybeRecord(0)), Number(maybeFn(0)), Number(maybeFn(1)));
console.log(Number(union(0)), Number(union(1)), Number(union(2)));
console.log(Number(listUnion(0)), Number(listUnion(1)));
console.log(Number(deep(0)), Number(deep(1)), Number(deep(2)));
console.log(Number(new Map([[1, 2]])), Number(new Set([1])), Number(/a/));
console.log(Number(Promise.resolve(1)));
class P { x = 1; }
console.log(Number(new P()), Number({ a: 1 }));
console.log(+f, +list, +union(0), +listUnion(1), +new P(), +maybeDate(8)!, +"0x10", +[]);
