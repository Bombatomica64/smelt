// Classes and types whose names start with a small letter, as parameters and variables do.
class f { n = 1; f(value: number): number { return this.n + value; } }
class value { constructor(public item: string) {} }
class _left { static count = 2; }
class $x {}
class F { n = 9; }
type index = { key: string; at: number };
class box<T> { constructor(public of: T) {} }
function g(f: number, value: string, index: index): string { return `${f} ${value} ${index.key}${index.at}`; }
const kept: unknown[] = [new f(), new value("v"), 3, "x"];
kept.push(new _left());
const at = kept.map((value, index) => `${index}:${typeof value}`);
console.log(at.join(), g(1, "two", { key: "k", at: 3 }));
console.log(new f().f(2), new F().n, new value("w").item, _left.count, new box("b").of);
console.log(new f(), new F(), new value("v"), f.name, F.name, new f().constructor.name, value.name);
console.log(kept[0] instanceof f, kept[0] instanceof F, new $x());
export {};
