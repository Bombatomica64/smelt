// Overrides whose rest list starts at another parameter, and generators that
// take their type from their body.
class Base<T> {
  one(a: T, ...rest: T[]): string { return `b${String(a)}/${rest.length}`; }
  go(a: T, b: T): string { return this.one(a, b, a); }
}
class Same<T> extends Base<T> { one(...every: T[]): string { return `s${every.length}:${every.map(String).join()}`; } }
class Num extends Base<number> { one(...every: number[]): string { return `n${every.reduce((a, b) => a + b, 0)}`; } }
class Str extends Base<string> { one(...every: string[]): string { return every.join("").toUpperCase(); } }
const all: [Base<string>, Base<number>, Base<string>, Base<number>] = [new Same<string>(), new Num(), new Str(), new Base<number>()];
console.log(all[0].go("a", "b"), all[1].go(1, 2), all[2].go("x", "y"), all[3].go(4, 5));
console.log(all[0].one("a"), all[1].one(1), all[2].one("x"), all[3].one(4, 5, 6));
function* gen(x = Math.max(1, 2)) { yield x; return `done`; }
const it = gen(); console.log(it.next(), it.next(), [...gen(9)]);
async function* ag(x = Math.max(1, 2)) { yield x; yield x + 1; }
const o = { *m(a = [1, 2].length) { yield a; yield* gen(a); } };
console.log([...o.m()]);
(async () => { for await (const v of ag()) console.log(v); })();
export {};
