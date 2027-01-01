// A function with declared parameters where the slot has untyped ones keeps its own types.
const later: ((of: any) => void)[] = [];
const log: string[] = [];
class Person { name = "ada"; }
function keep(value: Person): Person { later.push(function (of: Person) { log.push("f " + of.name); }); later.push((of: Person) => { log.push("a " + of.name); }); return value; }
function kept<T extends { name: string }>(value: T): T { later.push(function (of: T) { log.push("t " + of.name); }); return value; }
const person = keep(new Person());
kept(person);
person.name = "bob";
later.forEach((run) => run(person));
const table: Record<string, (value: any, by: any) => any> = {
  add: function (value: number, by: number) { return value + by; },
  join: function (value: string, by: string) { return value + by; },
};
console.log(log.join(), table.add(1, 2), table.join("a", "b"));
let held: (value: any) => any = function (value: number): number { return value * 2; };
console.log(held(4));
held = function (value: string): string { return value.toUpperCase(); };
console.log(held("x"));
export {};
