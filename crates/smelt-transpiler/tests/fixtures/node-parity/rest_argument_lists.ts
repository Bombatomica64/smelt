// Rest arguments of a generic callee.
function list<T>(...items: T[]): T[] { return items; }
function join<T>(sep: string, ...items: T[]): string { return items.join(sep); }
class Bus<T> { all: T[] = []; send(...items: T[]): number { return this.all.push(...items); } twice(item: T): number { return this.send(item, item); } }
const each = { list<T>(...items: T[]): T[] { return items; } };
function wrap<T>(a: T): T[] { return list(a, a); }
function outer<A, B>(a: A, b: B): [A[], B[]] { return [list(a), list(b, b)]; }
console.log(list(1, 2), list("a"), list<number | string>(1, "a"), list(), list(null, 1), list([1], [2, 3]));
console.log(join("-", 1, 2), join("+", "a"), wrap(true), wrap("w"), outer(1, "x"));
const bus = new Bus<number>(); bus.send(1, 2); bus.twice(3); console.log(bus.all, each.list(4, 5));
const made = list({ id: 1 }, { id: 2 }); made[0].id = 9; console.log(made);
const fns = list((n: number) => n + 1, (n: number) => n * 2); console.log(fns.map((f) => f(5)));
console.log(list(...[1, 2], 3), Math.max(...list(1, 7)));
