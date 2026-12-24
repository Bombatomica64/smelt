// Records an interface cannot be shown over in place because of what the class
// stores: a getter, a method, a field a subclass stores otherwise. A read runs the
// instance's own code, and a write through `||` reaches the instance.
interface Sized { size: number }
class Counter { private items: number[] = []; get size(): number { return this.items.length; } add(n: number): void { this.items.push(n); } }
interface Titled { title: string | number }
class Page { title: string | number = "p"; }
class Numbered extends Page { title: number = 1; }
interface Named { name: string; hello(): string }
class Person { name = "ann"; hello(): string { return "hi " + this.name; } }

function sizedOr(s: Sized | undefined, c: Counter) { return s || c; }
function sizedNullish(s: Sized | undefined, c: Counter) { return s ?? c; }
const counter = new Counter();
const s1 = sizedOr(undefined, counter);
const s2 = sizedNullish(undefined, counter);
counter.add(3);
console.log("getter", s1.size, s2.size, s1 === counter, s2 === counter, sizedOr({ size: 9 }, counter).size);

function titledOr(t: Titled | undefined, p: Page) { return t || p; }
function titledNullish(t: Titled | undefined, p: Page) { return t ?? p; }
const page = new Page();
const numbered = new Numbered();
const t1 = titledOr(undefined, page); t1.title = "q";
const t2 = titledNullish(undefined, numbered); t2.title = 5;
console.log("subclass", page.title, numbered.title, t1 === page, t2 === numbered);

function namedOr(n: Named | undefined, p: Person) { return n || p; }
function namedNullish(n: Named | undefined, p: Person) { return n ?? p; }
const person = new Person();
const n1 = namedOr(undefined, person); n1.name = "bob";
console.log("method ||", person.name, n1.hello(), n1 === person);
const n2 = namedNullish(undefined, person);
console.log("method ??", n2.hello(), n2 === person);
