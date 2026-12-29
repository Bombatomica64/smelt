// A slot of type `never` holds whatever untyped code put there.
function run(fn: (value: never) => string): string { return (fn as any)("text"); }
const untyped: any = (value: unknown) => "got " + String(value);
console.log(run(untyped));
function both(fn: (key: string, value: never) => unknown): unknown { return (fn as any)("k", 7); }
const pairUp: any = (key: unknown, value: unknown) => [key, value];
console.log(both(pairUp));
interface Row { id: number; none?: never }
const row = JSON.parse('{"id":1,"none":5}') as Row;
const erased: any = row;
console.log(erased.none, row);
const rejected = Promise.reject<never>(new Error("no"));
const all: any = { p: rejected };
all.p.catch((error: any) => console.log(error.message));
function applyNever(fn: (...args: never) => unknown, args: readonly unknown[]): unknown { return (fn as any)(...args); }
const kind = <T>(value: T): string => typeof value === "string" ? "text" : typeof value === "object" ? "object" : typeof value;
const wrap = <T>(value: T): { value: T } => ({ value });
const first = <T>(items: readonly T[], other: T): T => items.length > 0 ? items[0] : other;
const same = <T>(left: T, right: T): boolean => left === right;
const size = <T extends object>(value: T): number => Object.keys(value).length;
const put = <T>(items: T[], value: T): T[] => { items.push(value); return items; };
console.log(applyNever(kind, ["a"]), applyNever(kind, [{}]), applyNever(kind, [1]), applyNever(kind, [undefined]));
console.log(applyNever(wrap, ["a"]), applyNever(wrap, [[1]]));
console.log(applyNever(first, [[1, 2], 3]), applyNever(first, [[], "o"]));
console.log(applyNever(same, ["a", "a"]), applyNever(same, [1, "a"]), applyNever(size, [{ a: 1, b: 2 }]));
const list: unknown[] = [1];
console.log(applyNever(put, [list, "x"]) === list, list);
const oneNever = (fn: (value: never) => unknown, value: unknown): unknown => (fn as any)(value);
console.log(oneNever(kind, "a"), oneNever(wrap, [2]), oneNever(size, { q: 1 }));
// The result of an instance chosen by a `never` is the function's own.
function identity<T>(value: T): T {
  return value;
}
function noted<T>(value: T, seen: unknown[] = []): T {
  seen.push(value);
  return value;
}
const outer = (...args: readonly unknown[]): unknown => applyNever(noted, args);
console.log(applyNever(identity, ["a"]), applyNever(identity, [[1, "x"]]), outer({ a: 1 }));
