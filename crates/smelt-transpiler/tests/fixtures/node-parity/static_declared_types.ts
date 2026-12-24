// `static NAME: T = <literal>` holds any `T` a later write stores, not only the literal's type.
type U = number | string;
class C {
  static s: U = 1;
  static n: number | null = null;
  static m: string | undefined = "m";
  static a: any = 1;
  static #p: boolean | string = true;
  static readonly r: U = 7;
  static flip(): void { C.#p = "on"; }
  static show(): unknown { return C.#p; }
}
class D extends C {}
function other(): void { C.s = "4"; }
if (typeof C.s === "number") { C.s += 1; }
console.log(C.s, typeof C.s);
other();
if (typeof C.s === "string") { C.s += 1; }
console.log(C.s, typeof C.s);
console.log(C.n); C.n = 3; C.n += 1; console.log(C.n); C.n = null; console.log(C.n);
console.log(C.m); C.m = undefined; console.log(C.m, C.m ?? "none");
C.a = "x"; console.log(C.a, C.r);
console.log(C.show()); C.flip(); console.log(C.show());
D.s = true ? "d" : 1; console.log(D.s, C.s);
function local(): string { class L { static v: U = 1; } L.v = "t"; return `${L.v}`; }
console.log(local());
