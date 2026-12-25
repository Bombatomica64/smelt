// A field or an abstract method that a subclass declares again at a narrower type.
export {};
{
  class Animal {
    food: string | number = 1;
    set(n: number): void {
      this.food = n;
    }
    show(): string {
      return typeof this.food + ":" + this.food;
    }
  }
  class Dog extends Animal {
    declare food: string;
    constructor(f: string) {
      super();
      this.food = f;
    }
    loud(): string {
      return this.food.toUpperCase();
    }
  }
  class Pup extends Dog {
    yip(): number {
      return this.food.length;
    }
  }
  const d = new Dog("bone");
  console.log(d.food, d.food.length, d.show(), d.loud());
  const a: Animal = d;
  a.food = "rib";
  console.log(d.food, d.loud(), a.food);
  d.food = "fat";
  console.log(a.food, a.show());
  d.food += "ty";
  console.log(a.food);
  const p = new Pup("milk");
  console.log(p.yip(), p.food, p.show());
  const { food } = p;
  console.log(food.length);
  const copy = { ...p };
  console.log(copy.food.length);
  a.set(4);
  console.log(a.food, a.show());
  class Base {
    v: string | undefined;
    opt?: number;
    get has(): boolean {
      return this.v !== undefined;
    }
  }
  class Full extends Base {
    v: string = "x";
    opt = 3;
  }
  const f = new Full();
  console.log(f.v.length, f.has, f.opt + 1);
  const b: Base = f;
  b.v = undefined;
  console.log(b.has, b.v);
  class Node1 {
    next: Node1 | null = null;
    id = 1;
  }
  class Leaf extends Node1 {
    declare next: Leaf;
    tag = "l";
  }
  const l1 = new Leaf(),
    l2 = new Leaf();
  l1.next = l2;
  l2.id = 5;
  l2.tag = "m";
  console.log(l1.next.tag, l1.next.id);
  const n1: Node1 = l1;
  console.log(n1.next?.id, n1.next === l2);
}
{
  abstract class Shape {
    abstract label(): string | undefined;
    abstract pick(n: number): string | number;
    twice(): string {
      return (this.label() ?? "none") + this.pick(2);
    }
  }
  abstract class Exact extends Shape {
    abstract label(): string;
    abstract pick(n: number): number;
    len(): number {
      return this.label().length + this.pick(3);
    }
  }
  class Dot extends Exact {
    k = 1;
    label(): string {
      return "dot" + this.k;
    }
    pick(n: number): number {
      this.k += n;
      return this.k;
    }
  }
  class Loose extends Shape {
    label(): string | undefined {
      return undefined;
    }
    pick(n: number): string {
      return "p" + n;
    }
  }
  const exact = (n: number): Exact | null => (n > 0 ? new Dot() : null);
  const e: Exact = new Dot();
  console.log(e.label(), e.label().length, exact(1)?.label(), exact(0)?.label(), exact(1)?.label().length);
  console.log(e.pick(4) + 1, e.len(), e.twice(), new Loose().twice(), exact(1)?.pick(1));
  const all: Shape[] = [e, new Loose()];
  for (const s of all) console.log(s.label(), s.pick(1), s.label()?.length);
  const g = e.label.bind(e);
  console.log(g().length);
  const erased: any = e;
  console.log(erased.label(), erased.pick(1));
}
{
  class Cell<T> {
    value: T | undefined;
    items: T[] = [];
    constructor(v?: T) {
      this.value = v;
    }
    get(): T | undefined {
      return this.value;
    }
    put(v: T | undefined): void {
      this.value = v;
    }
  }
  class Num extends Cell<number> {
    declare value: number;
    double(): number {
      return this.value * 2;
    }
  }
  class Big extends Num {
    note = "n";
    more(): number {
      return this.double() + this.value;
    }
  }
  const b = new Big(4);
  console.log(b.more(), b.value.toFixed(1), b.get());
  b.put(7);
  console.log(b.value + 1, b.double());
  b.value += 3;
  console.log(b.get());
  b.value++;
  console.log(b.value);
  function twice<X extends Num>(x: X): number {
    x.value = x.value * 2;
    return x.value;
  }
  console.log(twice(b), b.get());
  class A {
    k: string | number | boolean = true;
  }
  class B extends A {
    k: string | number = 5;
  }
  class C extends B {
    k: string = "c";
    up(): string {
      return this.k.toUpperCase();
    }
  }
  const c = new C();
  const asB: B = c;
  const asA: A = c;
  console.log(c.up(), asB.k, asA.k);
  asB.k = 9;
  console.log(c.k, asA.k);
  asA.k = "z";
  console.log(c.up(), JSON.stringify(c), Object.keys(c));
  class Cat {
    food: string | null = null;
  }
  class Tom extends Cat {
    food = "fish";
  }
  class Dog {
    food = "bone";
  }
  function eat(x: Tom | Dog): number {
    return x.food.length;
  }
  console.log(eat(new Tom()), eat(new Dog()));
  const { food, ...rest } = new Tom();
  console.log(food, rest);
  const { more } = { more: new Tom().food };
  console.log(more);
  const cats: Cat[] = [new Tom(), new Cat()];
  for (const x of cats) console.log(x.food?.length, x instanceof Tom && x.food.length);
  const any1: any = new Tom();
  console.log(any1.food, JSON.stringify(any1));
  any1.food = "x";
  console.log(any1.food.length, any1);
  const t: Tom | null = cats.length ? new Tom() : null;
  console.log(t?.food.length, t?.food);
}
{
  interface Opts {
    deep: { n: number };
    tag?: string;
  }
  class Base {
    opts?: Opts;
    parent: Base | null = null;
    list: number[] | undefined = undefined;
    cb: ((n: number) => number | string) | undefined;
    kind: "a" | "b" = "a";
    run(): string {
      return (
        this.kind + (this.opts?.deep.n ?? "-") + (this.list?.length ?? "-") + (this.cb ? this.cb(1) : "-")
      );
    }
  }
  class Sub extends Base {
    opts: Opts = { deep: { n: 1 } };
    declare parent: Sub;
    list: number[] = [1];
    cb: (n: number) => number = (n) => n + 1;
    readonly kind = "b";
    name = "s";
  }
  const s = new Sub();
  console.log(s.run());
  s.opts.deep.n = 5;
  s.opts.deep.n += 1;
  s.list.push(3, 4);
  s.list[0] = 8;
  s.cb = (n) => n * 10;
  console.log(s.run(), s.list, s.opts, s.cb(3).toFixed(1));
  const base: Base = s;
  base.opts = { deep: { n: 40 }, tag: "t" };
  base.list = [9];
  s.list.push(2);
  console.log(s.opts.tag, s.opts.deep.n, s.list, base.list.length, base.run());
  const p = new Sub();
  p.name = "p";
  s.parent = p;
  s.parent.name += "q";
  s.parent.list.push(7);
  console.log(p.name, p.list, s.parent === p, base.parent?.kind);
  for (const v of s.list) console.log(v);
  const { deep } = s.opts;
  deep.n = 2;
  console.log(s.opts.deep.n);
  const l = s.list;
  l.push(1);
  console.log(base.list);
  class Err extends Error {
    cause: string = "why";
    name = "Err";
    code = 1;
  }
  const e = new Err("m");
  console.log(e.name, e.cause.length, e.message, `${e}`);
  try {
    throw e;
  } catch (x) {
    console.log(x instanceof Err && x.cause, (x as Error).cause);
  }
  abstract class Repo<V> {
    abstract find(k: string): V | undefined;
    abstract kid: Repo<V> | null;
    first(k: string): string {
      return String(this.find(k));
    }
  }
  abstract class Sure<V> extends Repo<V> {
    abstract find(k: string): V;
    use(): V {
      return this.find("u");
    }
  }
  class Len extends Sure<number> {
    kid: Len | null = null;
    kids: Len[] = [];
    find(k: string): number {
      return k.length;
    }
  }
  const len = new Len();
  len.kids.push(new Len());
  console.log(len.use() + 1, len.first("abc"), len.find("ab"), len.kids[0].kids.length);
  const sure: Sure<number> = len;
  console.log(sure.find("four") * 2, sure.kid);
}
{
  class Animal {
    food: string | number = 1;
    #id = 1;
    id(): number {
      return this.#id;
    }
    set(n: number): void {
      this.food = n;
    }
  }
  class Dog extends Animal {
    declare food: string;
    own(): string {
      return "two";
    }
  }
  const d = new Dog();
  console.log(d.food, d.id(), d.own());
  d.set(3);
  console.log(d.food, String(d.food), `${d.food}`);
  d.food = "s";
  console.log(d.food.length);
  try {
    d.set(4);
    console.log(d.food.toUpperCase());
  } catch (e) {
    console.log(e instanceof TypeError);
  }
  class S1 {
    static v: string | number = 1;
  }
  class S2 extends S1 {
    static v: string = "two";
  }
  console.log(S1.v, S2.v.length);
  S1.v = 5;
  console.log(S2.v);
}
