// Fields read and written above the class that declares them.

class Reader {
  constructor(public holder: Holder) {}

  step(): number {
    this.holder.count += 1;
    this.holder.half /= 2;
    return this.holder.count + this.holder.half;
  }

  text(): string {
    this.holder.tags.push("b");
    this.holder.on = !this.holder.on;
    this.holder.sizes.set("x", this.holder.count);
    this.holder.seen.add(this.holder.label);
    return `${this.holder.label.toUpperCase()} ${this.holder.tags.join("")} ${this.holder.on} ${this.holder.sizes.get("x")} ${this.holder.seen.size}`;
  }

  inherited(): number {
    this.holder.base += 1;
    return this.holder.base + this.holder.inner.depth;
  }

  given(): number {
    this.holder.base *= 2;
    this.holder.start += 1;
    return this.holder.start + this.holder.end;
  }

  toString(): string {
    this.holder.count += 1;
    return `reader ${this.holder.count}`;
  }
}

const arrow = (holder: Holder): number => {
  holder.count += 1;
  return holder.count;
};

const generic = (box: Box<number>): number => {
  box.uses += 1;
  box.items.push(box.value);
  return box.uses + box.items.length;
};

class Base {
  base = 10;
}

class Holder extends Base {
  count = 1;
  half = 5;
  label = "a";
  on = false;
  tags = ["a"];
  sizes = new Map<string, number>();
  seen = new Set<string>();
  inner = new Inner();
  reader?: Reader;

  constructor(
    public start: number,
    readonly end = 30,
  ) {
    super();
    this.reader = new Reader(this);
  }
}

class Inner {
  depth = 4;
}

class Box<T> {
  uses = 0;
  items: T[] = [];
  constructor(public value: T) {}
}

const holder = new Holder(20);
console.log(holder.reader!.step(), holder.count, holder.half);
console.log(holder.reader!.text());
console.log(holder.reader!.inherited(), holder.reader!.given());
console.log(String(holder.reader!), arrow(holder), holder.count);
console.log(generic(new Box(6)));

function inBody(): string {
  class Above {
    take(below: Below): number {
      below.count += 1;
      below.typed += 1;
      below.shared += 1;
      below.root += 1;
      below.held.depth += 1;
      return below.count + below.typed + below.shared + below.given + below.twice() + below.thrice() + below.root + below.held.depth;
    }
  }
  class Root {
    root = 7;
  }
  class Held {
    depth = 3;
  }
  class Shared extends Root {
    held = new Held();
    shared = 100;
    thrice(): number {
      return this.shared * 3;
    }
  }
  class Below extends Shared {
    count = 1;
    typed: number = 2;
    constructor(public given: number) {
      super();
    }
    twice(): number {
      return this.count * 2;
    }
  }
  const below = new Below(1000);
  return `${new Above().take(below)} ${below.count}`;
}

function inBlock(deep: boolean): number {
  if (deep) {
    const read = (later: Later): number => later.count + 1;
    class Later {
      count = 6;
    }
    return read(new Later());
  }
  return 0;
}

console.log(inBody());
console.log(inBlock(true), inBlock(false));
