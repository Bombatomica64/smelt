// A type parameter that is untyped in Rust stands beside one that is kept, in one record.
interface Named { name: string }
interface Ctx<This, Value> { name: string; access: { has(object: This): boolean; get(object: This): Value; set(object: This, value: Value): void } }
const log: string[] = [];
const later: ((of: any) => void)[] = [];
function field<This extends Named, V>(_value: undefined, context: Ctx<This, V>) {
  later.push(function (of: This) { log.push(`${of.name} has ${String(context.access.get(of))}`); });
  return function (this: This, value: V): V { log.push(`${this.name} begins`); return value; };
}
class Person implements Named { name = "ada"; age = 36; }
const context: Ctx<Person, number> = { name: "age", access: { has: (of: Person) => "age" in of, get: (of: Person) => of.age, set: (of: Person, value: number) => { of.age = value; } } };
const f = field(undefined, context);
const p = new Person(); console.log(f.call(p, 3) + 1); later.forEach((run) => run(p));
console.log(log.join("; "));
interface Pair<Left, Right> { left: Left; right: Right }
function shown<L extends Named, R>(pair: Pair<L, R>): L { log.push(pair.left.name + " " + String(pair.right)); return pair.left; }
const pair: Pair<Person, number> = { left: p, right: 4 };
console.log(shown(pair) === p, shown({ left: p, right: "x" }).age, log.slice(-2).join());
export {};
