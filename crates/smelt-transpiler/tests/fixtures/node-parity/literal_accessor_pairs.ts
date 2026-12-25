// The getter and the setter of an object literal, on the record the literal builds.
export {};
interface HasX { v: number; x: number; }
interface Named { first: string; last: string; readonly full: string; rename?(to: string): void; }
function twice(o: HasX): string { o.x = 5; o.x += 1; return `${o.x} ${o.v}`; }
const o: HasX = { v: 1, get x() { return this.v; }, set x(n) { this.v = n * 3; } };
console.log(twice(o), o.v, o.x);
const swapped: HasX = { set x(n) { this.v = n + 1; }, get x() { return this.v * 10; }, v: 2 };
console.log(twice(swapped), swapped.v);
function person(first: string, last: string): Named {
  return { first, last, get full() { return `${this.first} ${this.last}`; }, rename(to) { this.first = to; } };
}
const ada = person("Ada", "L");
const same = ada;
ada.first = "Bea";
console.log(ada.full, same.full);
same.rename?.("Cy");
console.log(ada.full, JSON.stringify(ada), Object.keys(ada).join());
let outside = 0;
const plain: HasX = { v: 1, get x() { return outside; }, set x(n) { outside = n; } };
plain.x = 4;
console.log(plain.x, outside, plain.v);
const copy: HasX = { ...o };
o.x = 1;
console.log(copy.x, o.x);
