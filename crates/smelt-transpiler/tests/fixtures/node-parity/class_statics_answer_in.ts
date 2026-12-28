// `in` and `Object.hasOwn` see the static fields of a class, which live in their own
// storage, and what a function inherits.
class Pet { static label = "pet"; }
interface Labelled { label: string }
function a(m: Labelled | (() => string)): string {
  if (typeof m === "function" && !("label" in m)) return "called " + (m as () => string)();
  return "class " + (m as Labelled).label;
}
function b<T extends Labelled>(m: T | (() => string)): string { return "label" in m ? "has" : "lacks"; }
function c(m: Labelled | (() => string)): string { return "label" in m ? "has" : "lacks"; }
function d<T extends Labelled>(m: T): string { return "label" in m ? "has" : "lacks"; }
console.log(a(Pet), a(() => "f"), a({ label: "o" }));
console.log(b(Pet), b(() => "f"), b({ label: "o" }));
console.log(c(Pet), c(() => "f"), c({ label: "o" }));
console.log(d(Pet), d({ label: "o" }));
class Animal { static label = "animal"; static make(): number { return 1; } }
class Cat extends Animal { static claws = 4; }
const animal: any = Animal; const cat: any = Cat;
const callable: any = Object.assign(() => 1, { tag: "t" });
console.log("label" in animal, "make" in animal, "nope" in animal, "name" in animal, "prototype" in animal, "length" in animal, "call" in animal);
console.log("label" in cat, "claws" in cat, Object.hasOwn(cat, "label"), Object.hasOwn(cat, "claws"), Object.hasOwn(animal, "make"), animal.hasOwnProperty("label"));
console.log("tag" in callable, "nope" in callable, Object.hasOwn(callable, "tag"), "call" in callable, "toString" in callable);
animal.extra = 1; console.log("extra" in animal, Object.hasOwn(animal, "extra"));
export {};
