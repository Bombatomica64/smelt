// Classes evaluated in a function, whose members use its bindings and make more
// instances.

function elements(): string {
  const made: { toString(): string }[] = [];
  class Item {
    toString(): string {
      made.push(new Item());
      return "item";
    }
  }
  made.push(new Item());
  return `${String(made[0])} ${made[0]} ${made.length}`;
}

function objects(): string {
  const rows: { a: number }[] = [];
  const last = { row: 0 };
  class Table {
    add(a: number): Table {
      rows.push({ a });
      last.row = a;
      return this;
    }
  }
  new Table().add(1).add(2);
  return `${JSON.stringify(rows)} ${last.row}`;
}

function erased(): number {
  const values: any = [1, 2];
  const three = (): number => 3;
  class Sum {
    total(): number {
      return three() + values.length;
    }
  }
  return new Sum().total();
}

function collections(): string {
  const seen = new Set<string>();
  const sizes = new Map<string, { size: number }>();
  const names: Record<string, { size: number }> = {};
  class Log {
    static made = 0;
    constructor(readonly name: string) {
      Log.made += 1;
      seen.add(name);
    }
    record = (size: number): Log => {
      sizes.set(this.name, { size });
      names[this.name] = { size };
      return new Log(`${this.name}${size}`);
    };
  }
  new Log("a").record(1).record(2);
  return `${Log.made} ${[...seen].join()} ${sizes.get("a1")?.size} ${JSON.stringify(names)}`;
}

function identity(): string {
  class Point {
    copy(): Point {
      return new Point();
    }
  }
  const point: unknown = new Point().copy();
  return `${point instanceof Point}`;
}

const inArrow = (): number => {
  const made: { size(): number }[] = [];
  class Part {
    size(): number {
      made.push(new Part());
      return made.length;
    }
  }
  const part = new Part();
  part.size();
  return part.size();
};

class Outer {
  run(): number {
    const made: { size(): number }[] = [];
    class Part {
      size(): number {
        made.push(new Part());
        return made.length;
      }
    }
    return new Part().size() + made.length;
  }
}

function siblings(n: number): string {
  class A { static size = n; v = 1; static up(): number { this.size += 1; return this.size; } }
  class C extends A { static note(): string { return `${A.size} ${C.size} ${A.up()}`; } m(): number { return A.size; } }
  class B {
    a = new A();
    m(): number { return A.size + A.up(); }
    static s(): number { return A.up(); }
    static set(k: number): void { A.size = k; }
    make(): boolean { const a = new A(); return a instanceof A && !(a instanceof C) && new C() instanceof A; }
    later = (): number => { A.size += 2; return [1, 2].map((x) => x + A.size)[0]!; };
  }
  class D { c = new C(); m(): string { return `${C.note()} ${this.c instanceof A} ${B.s()}`; } }
  A.up();
  const parts: unknown[] = [new B().m(), B.s(), A.size, C.note(), new C().m()];
  A.size = 50;
  parts.push(new B().m(), new B().make(), new A() instanceof A, new B().a instanceof A, new B().later());
  B.set(9);
  A.size += 1;
  parts.push(A.size, C.size, new D().m(), Object.keys(B).join(), Object.keys(A).join());
  return parts.join(" ");
}
function eachTurn(): string {
  const made: string[] = [];
  for (let i = 0; i < 3; i++) {
    class P { static at = i; }
    class Q { read(): number { P.at += 10; return P.at; } }
    const q = new Q();
    q.read();
    made.push(`${q.read()} ${P.at}`);
  }
  return made.join();
}

console.log(elements());
console.log(objects());
console.log(erased());
console.log(collections());
console.log(identity());
console.log(inArrow(), new Outer().run(), new Outer().run());
console.log(siblings(1));
console.log(siblings(10));
console.log(eachTurn());
