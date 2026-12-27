export {};
interface Named { name: string; age?: number }
class Pet { name = "Rex"; age = 3; kind = "dog"; }
class Cat extends Pet { lives = 9; }
class Kitten extends Cat { weeks = 2; }
class Rock { name = "rock"; }
class Holder { static name2 = "h"; static label = "static"; }
interface Labeled { label: string }
class Tag { label = "tag"; }
interface Boxed<T> { value: T }
class Crate<T> { value: T; constructor(value: T) { this.value = value; } }
class Sub extends Crate<number> { extra = 1; }
const pet = new Pet(), cat = new Cat(), kitten = new Kitten(), rock = new Rock();
const lit = { name: "lit", age: 1, z: true };
const all: Named[] = [pet, cat, kitten, rock, lit, { name: "own" }];
for (const n of all) {
  n.name += "!";
  console.log(n.name, n instanceof Pet, n instanceof Cat, n instanceof Kitten, n instanceof Rock, n instanceof Object);
}
const labels: Labeled[] = [Holder, new Tag(), { label: "plain" }];
for (const l of labels) { l.label += "?"; console.log(l.label, l instanceof Tag, l instanceof Holder, l instanceof Function); }
const maybe: Named | undefined = all.find((n) => n.name === "Rex!");
console.log(maybe instanceof Pet, all.find((n) => n.name === "none") instanceof Pet, maybe instanceof Cat);
const boxes: Boxed<number>[] = [new Sub(1), new Sub(2), { value: 3 }];
for (const b of boxes) { b.value += 1; console.log(b.value, b instanceof Crate, b instanceof Sub); }
if (all[1] instanceof Cat) { all[1].lives = 8; console.log(cat.lives, all[1].kind); }
const some = all[2]; if (some instanceof Cat) { some.lives -= 1; console.log(kitten.lives, some === kitten); }
const alone: Named = { name: "x" }; console.log(alone instanceof Pet);
const seen: Labeled[] = [Holder]; console.log(seen[0] instanceof Tag, seen[0] instanceof Function);
interface Kept { item: Named } const kept: Kept = { item: cat };
if (kept.item instanceof Pet) { kept.item.kind = "cat"; console.log(cat.kind, kept.item === cat); }
function lives(n: Named | null): number { return n instanceof Cat ? n.lives : 0; }
console.log(lives(cat), lives(lit), lives(null), lives(kitten));
let moving: Named = cat;
if (moving instanceof Cat) { console.log(moving.lives); moving = lit; console.log(moving.name, moving instanceof Cat); }
class Shape { id = 1; } class Round extends Shape { radius = 2; }
const shapes: Shape[] = [new Shape(), new Round()];
if (shapes[1] instanceof Round) { shapes[1].radius += 1; console.log(shapes[1].radius); }
interface Maybe { item?: Named; shape?: Shape | null }
const has: Maybe = { item: cat, shape: shapes[1]! }, lacks: Maybe = {};
for (const m of [has, lacks]) {
  if (m.item instanceof Cat) { m.item.lives += 1; console.log(cat.lives, m.item === cat); }
  if (m.shape instanceof Round) console.log(m.shape.radius);
  console.log(m.item instanceof Pet && m.item.kind, m.shape instanceof Round ? m.shape.radius : "none");
}
function first(list: Named[]): Cat | undefined { const found = list.find((n) => n instanceof Cat); return found instanceof Cat ? found : undefined; }
console.log(first(all)?.lives, first([lit]));

// A class without the property the interface leaves optional.
class Dog { name = "dog"; tricks = 3; }
function tricks(n: Named | null): number { return n instanceof Dog ? n.tricks : 0; }
function firstTricks(list: Named[]): number {
  if (list[0] instanceof Dog) { list[0].tricks += 1; return list[0].tricks; }
  return -1;
}
const dog = new Dog();
console.log(tricks(dog), tricks(null), tricks({ name: "own" }), firstTricks([dog]), dog.tricks, firstTricks([{ name: "own" }]));
