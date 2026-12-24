// Any number of element types see one array, and a value one of them cannot
// hold gets in the way of nobody who does not look at it.
class Animal {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
class Dog extends Animal {
  tricks = 1;
}
function names(xs: Animal[]): string {
  return xs.map((x) => x.name).join();
}

// The view in the middle is narrower than both ends, which each write.
function middle(): void {
  const animals: Animal[] = [new Dog("a")];
  const dogs = animals as Dog[];
  const anything: unknown[] = dogs;
  animals.push(new Animal("cat"));
  console.log("wide end", anything.length, dogs.length, (anything[1] as Animal).name);
  anything.push(new Dog("last"));
  console.log("erased end", animals.length, animals[2].name, dogs[2].name, dogs[0].name);
  dogs.push(new Dog("mid"));
  console.log("middle", anything.length, names(animals));
}
middle();

// Writes through a view that cannot hold every element.
function behind(): void {
  const dogs: Dog[] = [new Dog("a"), new Dog("b")];
  const animals: Animal[] = dogs;
  animals.push(new Animal("cat"));
  dogs.push(new Dog("c"));
  console.log("push", names(animals), dogs.length);
  dogs[0] = new Dog("A");
  console.log("store", names(animals), dogs[1].name);
  dogs.unshift(new Dog("first"));
  console.log("unshift", names(animals));
  console.log("shift", dogs.shift()?.name, dogs.pop()?.name, names(animals));
  dogs.pop();
  console.log("the cat left", dogs.map((dog) => dog.name).join());
  animals.push(new Animal("cat"));
  dogs[2] = new Dog("over");
  console.log("the cat replaced", dogs.map((dog) => dog.name).join());
  animals.push(new Animal("cat"));
  dogs.length = 1;
  console.log("cut", names(animals), dogs.map((dog) => dog.name).join());
}
behind();

// The same uses inside a `try`.
function tried(): void {
  const dogs: Dog[] = [new Dog("a")];
  const animals: Animal[] = dogs;
  animals.push(new Animal("cat"));
  try {
    dogs.push(new Dog("b"));
    dogs.pop();
    dogs.pop();
    console.log("try", dogs.length, dogs[0].name, names(dogs));
  } catch {
    console.log("not reached");
  }
}
tried();

// Lists read out of an erased value, written, and read out of it again.
interface Tagged {
  tags: string[];
}
const loaded: unknown = { tags: ["q"] };
const tags: string[] = (loaded as Tagged).tags;
tags.push("z");
console.log("erased", (loaded as Tagged).tags.join());

// A generic class's field of `T | number`.
class Bag<T> {
  items: (T | number)[];
  constructor(items: (T | number)[]) {
    this.items = items;
  }
}
function bag<T>(first: T, count: number): Bag<T> {
  return new Bag<T>([first, count]);
}
const made = bag("a", 2);
made.items.push("b");
made.items.push(3);
console.log("field", made.items.length, made.items.join());

// An erased callee that only grows the list.
function widen<T>(xs: T[], n: number): void {
  while (xs.length < n) xs.push(xs[0]);
}
const words = ["a"];
widen(words, 3);
console.log("grown", words.length, words.join());

// Two views written in turn.
const nums: number[] = [];
const maybe: (number | null)[] = nums;
for (let i = 0; i < 2000; i++) {
  if (i % 2 === 0) nums.push(i);
  else maybe.push(i);
}
console.log("in turn", nums.length, maybe[1998], nums[1999]);

// A list this function was handed goes on to a callee at another element
// type: one that returns, one that throws, one reached from a closure.
function append(xs: Animal[], fail: boolean): void {
  xs.push(new Dog("p"));
  if (fail) throw new Error("no");
}
function forward(xs: Dog[]): number {
  append(xs, false);
  return xs.length;
}
function caught(xs: Dog[]): number {
  try {
    append(xs, true);
  } catch {
    return xs.length;
  }
  return -1;
}
function nullable(xs: (number | null)[]): void {
  xs.push(2);
}
function plain(xs: number[]): void {
  xs.push(1);
  nullable(xs);
}
function repeated(xs: Dog[]): void {
  [1, 2].forEach(() => append(xs, false));
  xs.push(new Dog("own"));
}
const handed: Dog[] = [];
console.log("forward", forward(handed), caught(handed), handed.length);
const given: number[] = [];
plain(given);
repeated(handed);
console.log("handed on", given.join(), names(handed), handed[4].tricks);

// A generic callee's `(T | U)[]`, used at the types of the call.
function filled<T, U>(xs: readonly T[], value: U, start: number, end: number): Array<T | U> {
  const out: Array<T | U> = xs.slice();
  for (let i = start; i < end; i++) out[i] = value;
  return out;
}
function starred(): void {
  const starred = filled([1, 2, 3, 4], "*", 1, 3);
  const wider: (number | string | boolean)[] = starred;
  wider.push(true);
  console.log("starred", starred.length, wider.join());
}
starred();
