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

console.log(elements());
console.log(objects());
console.log(erased());
console.log(collections());
console.log(identity());
console.log(inArrow(), new Outer().run(), new Outer().run());
