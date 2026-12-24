// One array seen at two typed element types is one array: a write through
// either name is read through the other.

class Animal {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
class Dog extends Animal {
  tricks = 0;
}

function names(xs: Animal[]): string {
  return xs.map((x) => x.name).join(",");
}

// A callee that writes.
function add(xs: Animal[]): void {
  xs.push(new Animal("z"));
}
const dogs: Dog[] = [new Dog("d")];
add(dogs);
console.log("add", dogs.length, names(dogs));

// Every kind of write, each seen by the other name.
function writes(): void {
  const own: Dog[] = [new Dog("a"), new Dog("b"), new Dog("c")];
  const wide: Animal[] = own;
  wide[0] = new Dog("A");
  console.log("store", own[0].name, own === wide);
  own.push(new Dog("d"));
  console.log("push", wide.length, wide[3].name);
  wide.pop();
  console.log("pop", own.length);
  own.reverse();
  console.log("reverse", names(wide));
  wide.length = 1;
  console.log("length", own.length, names(own));
  wide.splice(0, 1, new Dog("s"), new Dog("t"));
  console.log("splice", own.length, own[1].name);
  own.sort((x, y) => (wide.length === 2 && x.name < y.name ? 1 : -1));
  console.log("sort", names(wide));
  console.log("same object", wide[0] === own[0], wide.indexOf(own[1]));
}
writes();

// Absences: `number` in `number | null` in `number | null | undefined`.
function absences(): void {
  const plain: number[] = [1, 2];
  const nullable: (number | null)[] = plain;
  const both: (number | null | undefined)[] = nullable;
  nullable.push(3);
  both.push(4);
  plain.push(5);
  console.log("absences", plain.join(), nullable.join(), both.join());
  both[0] = null;
  console.log("null", nullable[0], both[0], plain.length);
  both[1] = undefined;
  console.log("undefined", both[1], plain.length, nullable.length);
}
absences();

// A union, and two views at once.
function unions(): void {
  const nums: number[] = [1];
  const mixed: (number | string)[] = nums;
  const maybe: (number | null)[] = nums;
  mixed.push(2);
  maybe.push(3);
  nums.push(4);
  console.log("unions", nums.join(), mixed.join(), maybe.join());
}
unions();

// The same list for two parameters.
function pair(xs: Animal[], ys: Animal[]): void {
  xs.push(new Dog("p"));
  console.log("pair", xs === ys, ys.length);
}
pair(dogs, dogs);

// Kept in a field, written by a closure.
class Pen {
  animals: Animal[];
  constructor(animals: Animal[]) {
    this.animals = animals;
  }
}
const kept: Dog[] = [new Dog("k")];
const pen = new Pen(kept);
pen.animals.push(new Dog("l"));
kept.push(new Dog("m"));
console.log("field", kept.length, names(pen.animals));
const seen: Animal[] = kept;
const later = (): void => {
  seen.push(new Dog("n"));
};
later();
later();
console.log("closure", kept.length, names(kept));

// Nested lists: the outer and the inner array are shared.
const pens: Dog[][] = [[new Dog("x")]];
function grow(all: Animal[][]): void {
  all[0].push(new Dog("y"));
  all.push([new Dog("w")]);
}
grow(pens);
console.log("nested", pens.length, pens[0].length, names(pens[0]), names(pens[1]));

// Iterating one view while the other is written.
function walks(): void {
  const base: number[] = [1, 2, 3];
  const view: (number | null)[] = base;
  let sum = 0;
  for (const x of base) {
    if (x < 3) view.push(x * 10);
    sum += x;
  }
  console.log("for-of", sum, base.join());
  let count = 0;
  view.forEach(() => {
    count += 1;
    if (count === 1) base[1] = 7;
  });
  console.log("forEach", count, view.join());
}
walks();

// A callee that throws half way: what it wrote stays.
function half(xs: Animal[]): void {
  xs.push(new Dog("h"));
  throw new Error("half");
}
const partial: Dog[] = [];
try {
  half(partial);
} catch (error) {
  console.log((error as Error).message, partial.length);
}

// The value of an assignment to a module variable is the list assigned, also
// one built on the spot.
let stored: Animal[] = [];
function assigned(given: Dog[]): void {
  const same: Dog[] = (stored = given);
  stored.push(new Dog("s"));
  const fresh: Dog[] = (stored = [new Dog("t")]);
  stored.push(new Dog("u"));
  fresh.push(new Dog("v"));
  console.log("assigned", names(same), same === given, names(fresh), names(stored));
}
assigned([new Dog("r")]);

// The callee only reads the list, and what it calls meanwhile writes it. No
// other list of the program is a `Cat[]`.
class Cat extends Animal {
  lives = 9;
}
function watched(xs: Animal[], meanwhile: () => void): string {
  const before = names(xs);
  meanwhile();
  return `${before} ${xs.length} ${names(xs)}`;
}
const cats: Cat[] = [new Cat("c")];
const adopt = (): void => {
  cats.push(new Cat("e"));
};
console.log("read meanwhile", watched(cats, adopt));
