import { after, early } from "./a.ts";
import { later } from "./b.ts";
import type {} from "./late.ts";

declare global {
  interface Array<T> { last(): T | undefined; readonly second: T | undefined }
  interface String { a(): string; b(): string; c(): number; d(): string }
}

const tell = (f: () => unknown) => {
  try { console.log(f()); } catch (e) { console.log((e as Error).message, e instanceof TypeError); }
};

// An import cycle runs a call before the assignment.
console.log(after, early(), later([4]));

// The assignment has not run yet, and the questions about it.
const xs = [1, 2];
tell(() => xs.last());
console.log(typeof Array.prototype.last, "last" in [], !Array.prototype.last);
if (!Array.prototype.last) {
  Array.prototype.last = function <T>(this: T[]) { return this[this.length - 1]; };
}
tell(() => xs.last());
console.log(typeof Array.prototype.last, "last" in [], !Array.prototype.last);

// What a getter gives is not there.
console.log(xs.second, xs.second === undefined, xs.second ?? 4);
Object.defineProperty(Array.prototype, "second", { get: function <T>(this: T[]) { return this[1]; } });
console.log(xs.second, xs.second ?? 4);

// It runs where the program calls it, or not at all; one reads what is around it.
const x = "x", y = "y";
function install(prefix: string, on: boolean) {
  if (on) String.prototype.a = function () { return this + "a"; };
  String.prototype.b = function () { return prefix + this; };
}
tell(() => x.a());
tell(() => x.b());
install("p", false);
tell(() => x.a());
tell(() => x.b());
install("q", true);
tell(() => x.a());
tell(() => x.b());

// Two assignments, and a function that counts its calls.
String.prototype.d = function () { return "one"; };
tell(() => x.d());
String.prototype.d = function () { return "two"; };
tell(() => x.d());
let n = 0;
String.prototype.c = function count() { return ++n; };
tell(() => x.c() + y.c());

// A module that code asks for makes it.
const say = (s: string) => s.loud();
tell(() => say(x));
const { ready } = await import("./late.ts");
console.log(ready, say(x));
