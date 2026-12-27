// No class here has a static property: an interface sees one by a static method, or by the
// `name` and `length` every class has, and it is still the class.
interface Maker { make(): number }
class Factory { static make(): number { return 4; } }
class Plain { make(): number { return 5; } }
interface Named { name: string }
class Pet { name = "rex"; lives = 3; }
class Dog extends Pet { age = 2; }
function kind(m: Maker): string { return typeof m; }
function has(m: Named | string): string { return typeof m === "function" ? "class " + (m as Named).name : typeof m === "object" ? "object " + m.name : "text " + m; }
console.log(kind(Factory), kind(new Plain()), kind({ make: () => 6 }));
console.log(has(Pet), has(new Pet()), has("x"), has({ name: "own" }));
const all: Named[] = [new Pet(), new Dog(), { name: "own" }, Dog];
for (const one of all) {
  console.log(one instanceof Pet, one instanceof Dog, one instanceof Object, one instanceof Function, typeof one);
  if (one instanceof Dog) { one.age += 1; one.name = "older"; console.log(one.age, one.lives); }
  if (!(one instanceof Pet)) console.log("not a pet", one.name);
}
const kept: { item?: Named; pets: Named[] } = { item: all[1], pets: all };
if (kept.item instanceof Dog) { kept.item.lives = 9; console.log(kept.item.lives, kept.pets[1].name); }
console.log(JSON.stringify(all[1]));
interface Sized { length: number }
class Pair { constructor(public a: number, public b: number) {} }
const sized: Sized[] = [Pair, { length: 7 }];
for (const one of sized) console.log(one.length, typeof one, one instanceof Function);
class Remade { static make(): number { return 1; } }
const again: Maker = Remade;
again.make = () => 9;
const same: Maker = Remade;
console.log(again.make(), same.make(), typeof again);
function maybe(m?: Maker): string { return typeof m; }
const held: Named | string = Pet;
const list: (Named | string)[] = [Pet, "x"];
const kept2: { it: Named | null } = { it: Pet };
console.log(maybe(Factory), maybe(), typeof held, typeof list[0], typeof list[1], typeof kept2.it);
export {};
