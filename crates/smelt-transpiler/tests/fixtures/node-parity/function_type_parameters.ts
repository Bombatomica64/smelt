// Function expressions and object methods with type parameters of their own.
const each = {
  list<T>(...items: T[]): T[] { return items; },
  pair<A, B>(a: A, b: B): [A, B] { return [a, b]; },
  key<K extends string>(key: K): K { return key; },
  size: function <T>(items: T[]): number { return items.length; },
  arrow: <T>(item: T): T => item,
};
console.log(each.list(4, 5), each.list("a"), each.pair(1, "x"), each.key("k"), each.size([1, 2]), each.arrow(true));
interface Tools { first<T>(items: T[]): T; wrap: <T>(item: T) => T[] }
const tools: Tools = { first<U>(items: U[]): U { return items[0]; }, wrap: function <U>(item: U): U[] { return [item]; } };
console.log(tools.first([7, 8]), tools.first(["p"]), tools.wrap(3), tools.wrap({ id: 1 }));
function taker(n: number): <T>(items: T[]) => T[] { return function <U>(items: U[]): U[] { return items.slice(0, n); }; }
console.log(taker(2)([1, 2, 3]), taker(1)(["a", "b"]).length);
class Base { tag = "b"; ask(n: number): number { if (n < 0) throw new Error("neg"); return n + 1; } }
class Sub extends Base { extra = 1; }
function asked<E extends Base>(e: E, n: number): string { const log: unknown[] = []; try { log.push(e.ask(n)); } catch (error) { log.push((error as Error).message); } return `${e.tag} ${log.join()}`; }
function same<E extends Base>(e: E): E { const seen: unknown = 1; console.log(seen); return e; }
const s = new Sub();
console.log(asked(s, 1), asked(new Base(), -1), same(s) === s, same(s).extra);
