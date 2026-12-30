// A class instance in the property, seen as an interface; the view stores an object that is no instance.
class Animal { constructor(public age: number) {} grow(): number { return ++this.age; } }
class Dog extends Animal { constructor(age: number, public name: string) { super(age); } }
class Holder { constructor(public held: Animal) {} }
interface HasAge { age: number }
interface Named { held: HasAge }
function put(v: Named, x: HasAge): void { v.held = x; }
const h = new Holder(new Dog(1, "rex"));
put(h, new Dog(5, "bob")); console.log(h.held.grow(), h.held);
const plain = { age: 9 };
put(h, plain); plain.age = 10;
console.log(JSON.stringify(h), h);
const again: Named = h; again.held.age++; console.log(plain.age, again.held === plain);
let caught = "none";
try { console.log(h.held.grow()); } catch (e) { caught = e instanceof TypeError ? "TypeError" : "other"; }
console.log(caught);
put(h, new Animal(3)); console.log(h.held.grow());
export {};
