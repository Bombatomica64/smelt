// A remeda `purry`-style dispatcher compares the argument count with the
// implementation's `length`. The dispatcher lives in another module than the
// overloads, so the call is not folded to a typed instance and the read goes
// through its erased `(...args: never) => unknown` parameter.
import { keep } from "./lib.ts";
interface Cat { kind: "cat"; lives: number }
interface Dog { kind: "dog"; name: string }
type Pet = Cat | Dog;
const pets: Pet[] = [{ kind: "cat", lives: 9 }, { kind: "dog", name: "rex" }, { kind: "cat", lives: 3 }];
const isCat = (p: Pet): p is Cat => p.kind === "cat";
const cats = keep(pets, isCat);
console.log(cats.length, cats.map((c) => c.lives).join("+"));
const dogs = keep(pets, (p) => p.kind === "dog");
console.log(dogs.length, dogs[0].kind);
