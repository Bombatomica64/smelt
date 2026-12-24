// Lists and tuples of `T | string` in a generic record: what is read from a field is
// the object the record holds, so a write through it is a write to the record.
interface Opts<T> { many: (T | string)[]; pair: [(T | string)[], number]; maybe?: (T | string)[]; run: [(v: T | string) => T | string, number] }
const o: Opts<number> = { many: [1], pair: [[1], 2], run: [(v) => v, 1] };
o.many.push("s"); o.pair[0].push("t"); o.many[0] = 5;
o.maybe = [3]; o.maybe.push("q"); const m = o.maybe; if (m) m[0] = "z";
const held = o.many; held.push(8);
console.log(JSON.stringify(o.many), JSON.stringify(o.pair), JSON.stringify(o.maybe), held === o.many, o.run[0]("r"), o.run[0](2));
o.pair[1] = 9; o.pair[0] = ["n"]; o.run[0] = (v) => "p" + v;
console.log(JSON.stringify(o.pair), o.run[0](3));
// The same field at instances that bring an object: a class, an object type and a list
// are handed back as the object that was stored, also to a function that is generic.
interface Age { age: number }
class Dog { constructor(public age: number, public name: string) {} }
interface Slot<T> { held: T | string; many: (T | string)[]; rows?: T[] | string }
function older(a: Age): void { a.age += 1; }
function push<U>(o: U[] | string, next: U): void { if (typeof o !== "string") o.push(next); }
const dog = new Dog(1, "d");
const dogs: Slot<Dog> = { held: dog, many: [dog] };
if (typeof dogs.held !== "string") { dogs.held.age = 5; older(dogs.held); }
const firstDog = dogs.many[0];
if (typeof firstDog !== "string") { firstDog.age *= 2; older(firstDog); }
console.log(dog.age, dogs.held === dog);
const age: Age = { age: 1 };
const ages: Slot<Age> = { held: age, many: [age] };
if (typeof ages.held !== "string") { ages.held.age = 7; older(ages.held); }
console.log(age.age, ages.held === age);
const list = [1], row = [1];
const lists: Slot<number[]> = { held: list, many: [list] };
const rows: Slot<number> = { held: 1, many: [], rows: row };
if (typeof lists.held !== "string") lists.held.push(2);
push(lists.held, 3);
push(lists.many[0], 4);
if (rows.rows !== undefined) { if (typeof rows.rows !== "string") rows.rows.push(2); push(rows.rows, 3); }
console.log(list.join(), row.join());
