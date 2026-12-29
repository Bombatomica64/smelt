// The property holds a subclass, the view its base.
class Animal { constructor(public age: number) {} }
class Dog extends Animal { constructor(age: number, public name: string) { super(age); } bark(): string { return this.name + this.age; } }
class Cat extends Animal {}
class Kennel { constructor(public dog: Dog, public spare?: Dog) {} }
interface HasAnimal { dog: Animal; spare?: Animal }
function older(v: HasAnimal): void { v.dog.age++; if (!v.spare) v.spare = new Cat(1); }
function swap(v: HasAnimal, a: Animal): Animal { const old = v.dog; v.dog = a; return old; }
const rex = new Dog(3, "rex"); const k = new Kennel(rex);
older(k); console.log(rex.bark(), k.dog === rex, k);
const old = swap(k, new Dog(8, "bob")); console.log(old === rex, old instanceof Dog, k.dog.bark());
swap(k, new Cat(2)); console.log(JSON.stringify(k));
let r = "none"; try { r = k.dog.bark(); } catch (e) { r = e instanceof TypeError ? "TypeError" : "other"; } console.log(r);
export {};
