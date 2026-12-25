import { Animal, Cat } from "./cat.ts";
export interface Named { name: string; age?: number }
export interface Tagged extends Named { tag: string }
export function lives(n: Named): number { return n instanceof Cat ? n.lives : 0; }
export function plain(c: Cat): number { return c.lives + c.legs; }
export function meow(n: Named | null): string { return n instanceof Cat ? n.meow() + n.legs + n.tag : "none"; }
export function first(all: Named[]): number { if (all[0] instanceof Cat) { all[0].lives -= 1; return all[0].lives; } return -1; }
export function below(a: Animal): number { return a instanceof Cat ? a.lives : a.legs; }
const cat = new Cat("z");
console.log(lives(cat), lives({ name: "x" }), cat.other(cat), plain(cat), meow(cat), meow(null), first([cat]), cat.lives, below(cat), below(new Animal()));
console.log(cat.label(cat), cat.label({ name: "own", tag: "plain" }));

// The classes of this module, below the functions that test for them.
function rectangle(s: Shape): number { return s instanceof Rect ? s.h : 0; }
function firstRectangle(all: Shape[]): number { if (all[0] instanceof Rect) { return all[0].h; } return 0; }
function lodger(n: Named | null): string { return n instanceof Dog ? n.bark() + n.tricks : "none"; }
class Sorter { sort(n: Named): number { return n instanceof Dog ? n.tricks : -1; } }
class Shape { id = 1; }
class Rect extends Shape { h = 7; }
class Dog { name = "dog"; tricks = 3; bark(): string { return this.name; } }
const dog = new Dog();
console.log(rectangle(new Rect()), rectangle(new Shape()), firstRectangle([new Rect()]), firstRectangle([new Shape()]));
console.log(lodger(dog), lodger(cat), lodger(null), new Sorter().sort(dog), new Sorter().sort({ name: "own" }));
