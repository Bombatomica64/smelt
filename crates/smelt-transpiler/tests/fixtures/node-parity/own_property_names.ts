// The keys a value owns, enumerable or not: `getOwnPropertyNames`, `Reflect.ownKeys` and
// `hasOwn` answer from one list.
class Base {
  static made = 1;
  static make(): number {
    return 2;
  }
  static get last(): number {
    return 3;
  }
  kept = 1;
  run(): void {}
  get size(): number {
    return 1;
  }
}
class Derived extends Base {
  static own = 3;
  stop(): void {}
}
class Empty {}

const twice = (x: number): number => x * 2;
const show = (label: string, run: () => unknown): void => {
  try {
    console.log(label, run());
  } catch (error) {
    console.log(label, (error as Error).name, (error as Error).message);
  }
};

console.log(Object.getOwnPropertyNames(Base), Object.getOwnPropertyNames(Derived));
console.log(Object.getOwnPropertyNames(Empty), Reflect.ownKeys(Base));
console.log(Object.getOwnPropertyNames(Base.prototype), Object.getOwnPropertyNames(Derived.prototype));
console.log(Object.getOwnPropertyNames(new Base()), Object.keys(Base), Object.keys(Derived));

const classes: [string, any][] = [["Base", Base], ["Derived", Derived], ["prototype", Derived.prototype]];
for (const [name, held] of classes) {
  const asked = ["made", "make", "last", "own", "stop", "run", "name", "length", "prototype", "constructor"];
  console.log(name, asked.filter((key) => Object.hasOwn(held, key)).join());
  console.log(name, asked.filter((key) => key in held).join());
  // One list: every name it holds is owned.
  console.log(Object.getOwnPropertyNames(held).every((key) => Object.hasOwn(held, key)));
}

// A write through the subclass makes the static its own.
(Derived as any).made = 5;
console.log(Object.hasOwn(Derived, "made"), Object.getOwnPropertyNames(Derived).includes("made"), Base.made);
for (const held of [{}, [], twice, Base, new Derived()] as any[]) {
  console.log("constructor" in held, "toString" in held, "missing" in held);
}

console.log(Object.getOwnPropertyNames([1, 2]), Reflect.ownKeys([1, 2]));
console.log(Object.getOwnPropertyNames("ab"), Object.getOwnPropertyNames(5));
function sum(a: number, b: number): number {
  return a + b;
}
console.log(Object.getOwnPropertyNames(sum).sort(), Object.getOwnPropertyNames(twice));
console.log(Object.getOwnPropertyNames(new Error("m")), Object.getOwnPropertyNames(/a/));

const mark = Symbol("mark");
const mixed: any = { b: 1, 2: "two", [mark]: true, 1: "one" };
console.log(Reflect.ownKeys(mixed), Object.getOwnPropertyNames(mixed));

for (const absent of [null, undefined] as any[]) {
  show("names", () => Object.getOwnPropertyNames(absent));
  show("has", () => Object.hasOwn(absent, "a"));
  show("in", () => "a" in absent);
  show("own keys", () => Reflect.ownKeys(absent));
}
show("own keys of a number", () => Reflect.ownKeys(5 as any));
// What the runtime keeps about a prototype is no key of it.
console.log(Object.keys(Array.prototype), Object.keys(String.prototype), Object.entries(Array.prototype), JSON.stringify(Object.keys(Number.prototype)));
export {};
