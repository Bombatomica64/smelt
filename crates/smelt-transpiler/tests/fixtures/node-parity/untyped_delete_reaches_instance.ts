// A `delete` through an untyped value takes the property from the one object, however it is held and read.
{
  class Tagged {
    tag?: string = "t";
    n = 1;
  }
  const t = new Tagged();
  const a: any = t;
  delete a.tag;
  console.log(t.tag, "tag" in t, Object.keys(t).join());
  a.tag = "again";
  console.log(t.tag, Object.keys(t).join());
}

{
  class MarkedNote {
    tag?: string;
    n = 1;
    constructor(tag: string) {
      this.tag = tag;
    }
  }
  const t = new MarkedNote("t");
  const a: any = t;
  delete a.tag;
  console.log(a.tag, "tag" in a, t.tag, t);
}

{
  class Base {
    tag: string | undefined = undefined;
    own = 1;
  }
  class Sub extends Base {
    extra: string | undefined = "x";
  }
  class Deep extends Sub {
    more = 2;
  }
  class Again extends Base {
    tag: string | undefined = "again";
  }
  function look(label: string, value: Base): void {
    const loose: any = value;
    console.log(label, Object.keys(loose), "tag" in loose, value.tag, value);
    delete loose.tag;
    console.log(label, Object.keys(loose), "tag" in loose, value.tag, value);
    console.log(label, JSON.stringify(value), Object.keys(value), "tag" in value);
    loose.tag = "back";
    console.log(label, Object.keys(loose), value.tag, value);
  }
  look("base", new Base());
  look("sub", new Sub());
  look("deep", new Deep());
  look("again", new Again());
  const sub = new Sub();
  const loose: any = sub;
  delete loose.extra;
  delete loose.tag;
  console.log(sub, sub.extra, sub.tag, "extra" in sub, { ...sub });
  sub.tag = "typed";
  console.log(sub, Object.entries(sub));
}

{
  abstract class Shape {
    label: string | null | undefined;
    constructor(label?: string | null) {
      this.label = label;
    }
    abstract area(): number;
  }
  class Square extends Shape {
    side: number;
    constructor(side: number, label?: string | null) {
      super(label);
      this.side = side;
    }
    area(): number {
      return this.side * this.side;
    }
  }
  class Round extends Shape {
    area(): number {
      return 3;
    }
  }
  const shapes: Shape[] = [new Square(2), new Square(3, null), new Round("round")];
  for (const shape of shapes) {
    const loose: any = shape;
    console.log(shape, shape.label === undefined, "label" in shape);
    delete loose.label;
    console.log(shape, shape.label === undefined, "label" in shape, shape.area());
  }
}

{
  // a required field, an object shape, a key computed at run time, a generic class, two holders
  class Num {
    n: number;
    label = "l";
    constructor(n: number) {
      this.n = n;
    }
  }
  const num = new Num(3);
  const an: any = num;
  delete an.n;
  console.log(an.n, "n" in an, Object.keys(num), "n" in num, num, JSON.stringify(num));
  an.n = 4;
  console.log(num, num.n);
  interface Row {
    id: number;
    note?: string;
  }
  const row: Row = { id: 1, note: "x" };
  const ar: any = row;
  const other = row;
  delete ar.note;
  console.log(row.note, "note" in row, other, Object.keys(other), JSON.stringify(row), { ...other });
  row.note = "typed";
  console.log(row, ar, Object.keys(ar));
  class Opts {
    a?: string = "a";
    b?: number = 2;
    c = true;
  }
  function drop(o: any, key: string): boolean {
    return delete o[key];
  }
  const opts = new Opts();
  console.log(drop(opts, "a"), opts.a, "a" in opts, opts, Object.entries(opts));
  opts.a = "back";
  console.log(opts, JSON.stringify(opts));
  class Held<T> {
    value?: T;
    size = 1;
    constructor(value: T) {
      this.value = value;
    }
  }
  const held = new Held("v");
  const ah: any = held;
  delete ah.value;
  console.log(held.value, "value" in held, held, Object.keys(held));
  ah.value = "w";
  console.log(held.value, held);
  class Holder {
    one: Opts;
    two: Opts;
    constructor(one: Opts, two: Opts) {
      this.one = one;
      this.two = two;
    }
  }
  const shared = new Opts();
  const holder = new Holder(shared, shared);
  const loose: any = holder;
  delete loose.one.b;
  console.log(holder.two.b, "b" in shared, holder);
  holder.one.b = 9;
  console.log(shared, holder.one === holder.two);
  const { a: taken, ...left } = shared;
  console.log(taken, left, Object.values(shared));
  for (const k in shared) console.log(k);
}
