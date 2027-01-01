// An untyped member of the object makes the checker take `any` for the type parameter of the call.
interface Named { name: string }
interface Ctx<This, Value> { access: { has(object: This): boolean; get(object: This): Value; set(object: This, value: Value): void } }
class Person { name = "ada"; title: string = "dr"; }
function upper<This extends Named>(context: Ctx<This, string>) {
  return function (this: This, value: string): string { return this.name + value; };
}
const f = upper({ access: { has: (of: any) => "title" in of, get: (of: Person) => of.title, set: (of: Person, value: string) => { of.title = value; } } });
console.log(f.call(new Person(), "x"));
function changed<This, Value>(context: Ctx<This, Value>, on: This, value: Value): string {
  const before = context.access.get(on);
  context.access.set(on, value);
  return `${String(context.access.has(on))} ${String(before)} ${String(context.access.get(on))}`;
}
const person = new Person();
console.log(changed({ access: { has: (of: any) => "title" in of, get: (of: any) => of.title, set: (of: any, value: string) => { of.title = value; } } }, person as any, "prof"));
console.log(person.title);
interface Box<T> { held: { value: T }; show(value: T): string }
function shown<T>(box: Box<T>): string { return box.show(box.held.value); }
const parsed: any = JSON.parse('{"n": 3}');
console.log(shown({ held: { value: parsed }, show: (value) => `n ${value.n}` }), shown({ held: { value: 4 }, show: (value) => value.toFixed(1) }));
export {};
