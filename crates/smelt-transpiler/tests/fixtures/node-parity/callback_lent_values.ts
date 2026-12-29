// A callback written for a generic function reads the values it is lent, and
// takes a copy of its own where it does more than read them.
interface P { name: string; age: number; tags: string[] }
const made = (name: string, age: number): P => ({ name, age, tags: [name] });

function same<T>(xs: T[], eq: (a: T, b: T) => boolean): number {
  let count = 0;
  for (const x of xs) if (eq(x, xs[0])) count++;
  return count;
}
function each<T, R>(xs: T[], f: (x: T, i: number, all: T[]) => R): R[] {
  const out: R[] = [];
  xs.forEach((x, i) => { out.push(f(x, i, xs)); });
  return out;
}
const people = [made("a", 1), made("b", 2), made("a", 3)];

// Only read: members, elements, a comparison, several blocks, fewer parameters.
console.log(same(people, (a, b) => a.name === b.name), same(people, (a, b) => a === b));
console.log(same(["x", "y", "x"], (a, b) => a === b), same([1, 2, 1], (a, b) => a === b), same([NaN, 1], (a, b) => a === b));
console.log(each(people, (p) => p.tags[0] + p.age), each(people, (p, i, all) => p.age * i + all.length));
console.log(each(people, (p) => { if (p.age > 2) return "old"; for (const t of p.tags) if (t === "b") return t; return p.name; }));

// Assigned: the caller's value stays as it was.
console.log(each(people, (p) => { p = made("new", p.age + 1); return p.name + p.age; }), people.map((p) => p.name).join());
console.log(each([1, 2], (n) => { n += 1; return n; }), each(["s"], (s) => { s += "!"; return s; }));

// Written through: every holder of the object sees it.
console.log(each(people, (p) => { p.age += 10; p.tags.push("t"); return p.age; }), people[0].age, people[0].tags);

// Returned and stored: the object itself, not another one.
const kept: P[] = [];
const back = each(people, (p) => p);
each(people, (p) => { kept.push(p); return 0; });
console.log(back[1] === people[1], kept[2] === people[2], kept.length);

// Captured by a closure that outlives the call.
const later = each(people, (p) => () => p.name + p.age);
people[0].name = "changed";
console.log(later.map((f) => f()));

// Handed on whole.
const label = (p: P): string => `${p.name}/${p.age}`;
console.log(each(people, (p) => label(p) + label(p)));

// Used twice, and once by name after that.
const byAge = (a: P, b: P): boolean => a.age === b.age;
function twice(): string {
  const byName = (a: P, b: P): boolean => a.name === b.name;
  return `${same(people, byName)} ${same(people, byName)} ${same(people, byAge)} ${byName(people[1], people[1])}`;
}
console.log(twice());

// The callback changes the list whose element it is lent.
const shrinking = [made("p", 1), made("q", 2), made("r", 3), made("s", 4)];
console.log(each(shrinking, (p) => { shrinking.pop(); return p.name + shrinking.length; }), shrinking.length);
const swapped = [made("u", 1), made("v", 2)];
console.log(each(swapped, (p) => { swapped[0] = made("w", 9); swapped[1] = made("z", 8); return p.name + p.age; }));

// Two at a time, under every operator of a type.
function pairs<T, R>(xs: T[], f: (a: T, b: T) => R): R[] { const out: R[] = []; for (let i = 1; i < xs.length; i++) out.push(f(xs[i - 1], xs[i])); return out; }
const big = [3n, 10n, -4n];
console.log(each(big, (n) => n + 1n), each(big, (n) => n * n), each(big, (n) => -n), each(big, (n) => n > 1n), each(big, (n) => n === 10n), each(big, (n) => n % 3n));
console.log(pairs(big, (a, b) => a + b), pairs(big, (a, b) => a < b), pairs(big, (a, b) => a === b), pairs(big, (a, b) => a & b), pairs(big, (a, b) => a == b));
console.log(each(big, (n) => `${n}`), each(big, (n) => Number(n) + 0.5), each(big, (n) => (n ? "y" : "n")), each(big, (n) => typeof n), each(big, (n) => n << 2n));
const words = ["b", "a", "cc"];
console.log(pairs(words, (a, b) => a < b), pairs(words, (a, b) => a === b), pairs(words, (a, b) => a + b), pairs(words, (a, b) => a >= b), each(words, (w) => w === "a" ? w : w + "!"), each(words, (w) => (w ? 1 : 0)));
const days = [new Date(5), new Date(3)];
console.log(pairs(days, (a, b) => a < b), pairs(days, (a, b) => a.getTime() - b.getTime()), pairs(days, (a, b) => +a + +b), pairs(days, (a, b) => a === b));
const lists = [[1, 2], [3]];
console.log(pairs(lists, (a, b) => a === b), pairs(lists, (a, b) => [...a, ...b]), pairs(lists, (a, b) => a.concat(b).length), each(lists, (l) => `${l}`));
const opts: (number | undefined)[] = [1, undefined];
console.log(each(opts, (o) => o ?? 7), pairs(opts, (a, b) => a === b), each(opts, (o) => o === undefined));
const mixed: (string | number)[] = [1, "a", 1];
console.log(pairs(mixed, (a, b) => a === b), each(mixed, (m) => typeof m === "string" ? m + "s" : m + 1), pairs(mixed, (a, b) => a == b));
type Point = { x: number; s: string }; const ps: Point[] = [{ x: 1, s: "q" }, { x: 2, s: "r" }];
console.log(pairs(ps, (a, b) => a.x + b.x), pairs(ps, (a, b) => a.s < b.s), pairs(ps, (a, b) => a === b), each(ps, (p) => p), each(ps, (p) => ({ ...p })));
abstract class Shape<T> { abstract each(a: T, ...more: T[]): string; }
class Nums extends Shape<number> { each(...xs: number[]) { return "n" + xs.reduce((a, b) => a + b, 0); } }
class Texts extends Shape<string> { each(a: string, ...more: string[]) { return a + more.join("-"); } }
class Bigs extends Shape<bigint> { each(...xs: bigint[]) { return "b" + xs.length + xs[0]; } }
// A method of a type parameter, answered by classes that fix it.
function run<T>(s: Shape<T>, a: T, b: T): string { return s.each(a, b, a); }
console.log(run(new Nums(), 1, 2), run(new Texts(), "x", "y"), run(new Bigs(), 4n, 5n));

// Lent by a static method and by a method.
class Util {
  static pick<T>(xs: T[], cb: (v: T) => boolean): T[] { return xs.filter(cb); }
  static first<T>(xs: T[], cb: (v: T) => boolean = () => true): T | undefined { return xs.find(cb); }
  many<T>(xs: T[], cb: (v: T) => boolean): T[] { return xs.filter(cb); }
}
const long = (t: string): boolean => t.length > 1;
console.log(Util.pick([1, 2, 3], (v) => v > 1), Util.pick(words, (t) => t.length > 1), Util.pick(words, long), Util.pick(big, (n) => n > 4n));
console.log(new Util().many(words, (t) => t.length > 1), new Util().many(words, long), Util.first(words), Util.first(ps, (p) => p.x > 1));
export {};
