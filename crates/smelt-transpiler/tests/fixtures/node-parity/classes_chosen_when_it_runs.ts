import { Loud, type Maker, maybe, Twice } from "./mixins.ts";

class A {
  static kind = "a";
  constructor(public x: number = 0) {}
  show() {
    return "a" + this.x;
  }
}
class B {
  static kind = "b";
  constructor(public x: number = 0) {}
  show() {
    return "b" + this.x;
  }
}
class C extends A {
  show() {
    return "c" + super.show();
  }
}

function Tagged<T extends Maker>(Base: T) {
  return class Tagged extends Base {
    static made = 0;
    tag = "t";
    twice() {
      return this.show() + this.show();
    }
  };
}

// Each item of a list, by a callback and as the callback.
for (const Made of [A, B].map((one) => Tagged(one))) {
  Made.made += 1;
  const made = new Made(1);
  console.log(made.tag, made.twice(), made instanceof Made, made instanceof A, Made.name, Made.made);
}
for (const Made of [A, B].map(Tagged)) console.log(new Made(2).twice());
console.log(new (Tagged(Tagged(A)))(3).twice());

// A condition, a variable, a parameter, a list that grows.
function pick(first: boolean) {
  return first ? A : B;
}
console.log(new (Tagged(pick(true)))(4).twice(), new (Tagged(pick(false)))(5).twice());
let which: Maker = A;
for (let turn = 0; turn < 2; turn++) {
  console.log(new (Twice(which))().show(), new (Twice(which, 3))().show());
  which = C;
}
function wrap(Base: Maker) {
  return new (Tagged(Base))(6).twice();
}
console.log(wrap(B), wrap(C));
const grown: any[] = [A];
grown.push(C);
console.log(grown.map((one) => new (Tagged(one))(7).twice()).join(" "));

// A value that says nothing of its class, with arguments that go on to the class.
const all: Record<string, any> = { a: A, b: B };
function named(name: string): any {
  return all[name];
}
for (const name of ["a", "b"]) {
  const Made = Loud(named(name), { mark: "#" }, name, "z");
  console.log(new Made(8).show(), Made.loud, Made.name);
}

// A comparison the program writes reads the class, which is not evaluated yet here.
function isLate(Base: any): boolean {
  return Base === D;
}
function Early(Base: any): any {
  if (Base === D) return undefined;
  return class extends Base {
    early = true;
  };
}
for (const call of [() => isLate(A), () => Early(A), () => Early(all["b"])]) {
  try {
    console.log(call());
  } catch (error) {
    console.log((error as Error).name, (error as Error).message);
  }
}

// Classes that an object gets later.
class D {
  show() {
    return "d";
  }
}
const later: Record<string, any> = { a: A };
Object.assign(later, { d: D }, { b: B });
for (const name of Object.keys(later)) console.log(new (Tagged(later[name]))(1).twice());

console.log(isLate(A), isLate(D), Early(D), new (Early(A))(4).early, new (Early(all["b"]))(4).early);

// No class at all.
for (const one of [A, undefined, C]) {
  const Made = maybe(one);
  if (typeof Made === "string") console.log(Made);
  else console.log(new Made(9).show(), new Made().some);
}
for (const wrong of [undefined, 5, "text"]) {
  try {
    Loud(wrong as any);
  } catch (error) {
    console.log(error instanceof TypeError, (error as Error).message);
  }
}
