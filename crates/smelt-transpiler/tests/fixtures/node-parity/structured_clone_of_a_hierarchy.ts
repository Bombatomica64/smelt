export {};
interface Named { name: string; age?: number }
class Pet { name = "Rex"; age = 3; tags = ["a"]; rename(n: string): void { this.name = n; } }
class Cat extends Pet { lives = 9; friend?: Pet; }
class Solo { n = 1; }
class Duo extends Solo { m = [2]; }
abstract class Shape { id = 1; abstract area(): number; }
class Square extends Shape { side = [2]; area(): number { return this.side[0]! ** 2; } }
const pet = new Pet(), cat = new Cat(); cat.friend = pet;
const all: Named[] = [pet, cat, { name: "own" }];
for (const n of all) { const c = structuredClone(n); c.name += "!"; console.log(c.name, n.name, c === n, c.age, Object.keys(c).join()); }
const kept: Pet[] = [pet, cat];
for (const p of kept) { const c = structuredClone(p); c.tags.push("z"); console.log(c.tags.length, p.tags.length, Object.keys(c).join()); }
const cc = structuredClone(cat); cc.friend!.name = "other"; cc.lives -= 1; console.log(pet.name, cat.lives, cc.lives, cc.tags !== cat.tags);
const both = structuredClone([cat, cat, pet]); console.log(both[0] === both[1], both[0] === cat, (both[0] as Cat).friend === both[2]);
const d = structuredClone(new Duo()); d.m.push(3); d.n = 5; console.log(d.n, d.m.length);
const s: Shape = structuredClone(new Square() as Shape); console.log(s.id);
{
abstract class Figure { id = 1; tags = ["s"]; abstract area(): number; describe(): string { return `${this.id}:${this.area()}`; } }
class Box extends Figure { side = [2]; area(): number { return this.side[0]! ** 2; } }
class Big extends Box { extra = 3; area(): number { return super.area() * 2; } }
class Tool { uses = 0; run(): string { return "tool"; } both(): string { return this.run() + this.uses; } }
class Saw extends Tool { teeth = [1, 2]; run(): string { return "saw"; } }
const figures: Figure[] = [new Box(), new Big()];
for (const s of figures) {
  const c = structuredClone(s);
  c.id = 9; c.tags.push("c");
  console.log(c.id, s.id, c.tags.join(), s.tags.join(), c === s, s.describe(), Object.keys(c).sort().join());
}
const saw = new Saw(); const copy = structuredClone(saw);
copy.teeth.push(3); copy.uses += 1;
console.log(copy.teeth.length, saw.teeth.length, copy.uses, saw.uses, saw.both());
const tools: Tool[] = [saw, new Tool(), saw]; const many = structuredClone(tools);
console.log(many[0] === many[2], many[0] === saw, many.map((t) => t.uses).join());
}
