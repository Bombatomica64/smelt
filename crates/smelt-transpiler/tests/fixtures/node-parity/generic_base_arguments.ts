// A base's type parameter bound to a type made of the subclass's own, which has
// another name (`C<U> extends A<U[]>`) or the same one (`S<T> extends A<T[]>`),
// in methods, also of an instance that crosses `unknown`, and in properties that
// hold a function.
export {};
function keep<T>(x: T): T { return x; }

{
  class A<T> { constructor(protected item: T) {} get(): T { return this.item; } put(x: T): T { this.item = x; return x; } }
  class C<U> extends A<U[]> { first(): U | undefined { return this.item[0]; } override get(): U[] { return super.get().slice(1); } }
  class S<T> extends A<T[]> { first(): T | undefined { return this.item[0]; } override get(): T[] { return super.get().slice(1); } }
  const c = new C<number>([1, 2, 3]);
  const s = new S<string>(["a", "b", "c"]);
  console.log(c.first(), c.get().join(), c.put([7, 8]).length, c.first(), c.get().join());
  console.log(s.first(), s.get().join(), s.put(["q"]).length, s.first(), s.get().length);
  const back = keep<unknown>(s) as S<string>;
  console.log(back.first(), back.put(["z", "w"]).join("+"), s.get().join());
}

{
  class Held<T> {
    constructor(public hit: (x: T) => string, public made: () => T, public same: (x: T) => T) {}
    run(x: T): string { return this.hit(x); }
  }
  class HeldList<U> extends Held<U[]> { twice(x: U): string { return this.hit([x, x]); } count(): number { return this.made().length; } }
  class HeldSame<T> extends Held<T[]> { twice(x: T): string { return this.hit([x, x]); } count(): number { return this.made().length; } }
  const list = new HeldList<number>((x) => "l" + x.join("-"), () => [1, 2], (x) => x);
  const same = new HeldSame<string>((x) => "s" + x.join("-"), () => ["p"], (x) => [...x, "!"]);
  console.log(list.twice(4), list.run([1, 2]), list.hit([9]), list.count(), list.made().join(), list.same([5]).length);
  console.log(same.twice("t"), same.run(["m", "n"]), same.hit(["k"]), same.count(), same.made().join(), same.same(["r"]).join(""));
  const hit = same.hit;
  console.log(hit(["u", "v"]));
  const listBack = keep<unknown>(list) as HeldList<number>;
  const sameBack = keep<unknown>(same) as HeldSame<string>;
  console.log(listBack.twice(6), listBack.count(), listBack.same([1, 2]).join(), listBack.hit === list.hit);
  console.log(sameBack.twice("r"), sameBack.count(), sameBack.same(["e"]).join(""), sameBack.made === same.made);
}

{
  class Plain<T> { constructor(public made: () => T[], public last: (xs: T[], other: T) => T) {} count(): number { return this.made().length; } }
  const plain = new Plain<string>(() => ["p", "q"], (xs, other) => xs[xs.length - 1] ?? other);
  const back = keep<unknown>(plain) as Plain<string>;
  console.log(back.count(), back.made().join(), back.last(["x", "y"], "z"), back.last([], "z"));
}

{
  function each<T>(x: T, f: (v: T) => T): T { return f(x); }
  function pair<T>(x: T): T[] { return each([x], (v) => [...v, ...v]); }
  function named<U>(x: U, g: (v: U[]) => U[]): number { return each([x], g).length; }
  function maps<K, V>(k: K, v: V): number { return each(new Map<K, V>([[k, v]]), (m) => { m.set(k, v); return m; }).size; }
  console.log(pair(3).join(), pair("a").join(), named(1, (v) => [...v, 2, 3]), maps("k", 1));
}
