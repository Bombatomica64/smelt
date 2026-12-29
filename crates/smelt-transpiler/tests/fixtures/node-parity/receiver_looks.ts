// `this` where a value is only looked at, in a method, a getter and a closure
// inside a method: of a class with a subclass, of a generic one, of ones whose
// methods write, and of one that is only read.
class Point {
  constructor(
    public x: number,
    public label: string,
  ) {}

  toString(): string {
    return `Point(${this.x})`;
  }

  compared(other: Point): string {
    const same = this === other;
    const others = this !== other;
    const loose = this == other;
    return [same, others, loose, Object.is(this, other)].join(",");
  }

  described(): string {
    const kind = typeof this;
    const isPoint = this instanceof Point;
    const isFar = this instanceof Far;
    return `${kind} ${isPoint} ${isFar} ${this} ${String(this)}` + " " + this;
  }

  keyed(names: Record<string, number>): string {
    const own = Object.keys(this).join("|");
    const found = names[String(this)] ?? -1;
    const has = "label" in this;
    return `${own} ${found} ${has} ${JSON.stringify(this)}`;
  }

  printed(): void {
    console.log(this);
    console.log("point", this, [this.x]);
    console.log([this]);
  }

  get text(): string {
    console.log(this);
    return `${typeof this} ${this} ${this instanceof Far} ${Object.keys(this).length}`;
  }

  get isFirst(): boolean {
    return this === seen[0];
  }

  held(other: Point): () => string {
    return () => {
      console.log(this);
      const kinds = `${typeof this} ${this instanceof Far} ${this === other}`;
      return `${kinds} ${this} ${String(this)} ${Object.keys(this).join("|")} ${JSON.stringify(this)}`;
    };
  }

  isIn(points: Point[], byPoint: Map<Point, string>, set: Set<Point>): string {
    const at = points.indexOf(this);
    return `${points.includes(this)} ${at} ${byPoint.get(this)} ${byPoint.has(this)} ${set.has(this)}`;
  }
}

class Far extends Point {
  describedAgain(): string {
    console.log(this);
    return `${this.described()} / ${this instanceof Point} ${this}`;
  }
}

const seen: Point[] = [];
const near = new Point(1, "near");
const far = new Far(9, "far");
seen.push(near, far);
const byPoint = new Map<Point, string>([[near, "n"]]);
for (const point of seen) {
  console.log(point.compared(near), point.compared(new Point(1, "near")));
  console.log(point.described());
  console.log(point.keyed({ "Point(9)": 4 }));
  point.printed();
  console.log(point.text, point.isFirst);
  console.log(point.held(far)());
  console.log(point.isIn(seen, byPoint, new Set([far])));
}
console.log(far.describedAgain());

class Holder<T> {
  constructor(public held: T) {}

  toString(): string {
    return `Holder(${this.held})`;
  }

  looks(other: Holder<T>): string {
    console.log(this);
    return `${this === other} ${typeof this} ${this instanceof Holder} ${this} ${Object.keys(this)}`;
  }

  get text(): string {
    console.log("holder", this);
    return `${this}`;
  }

  later(): () => string {
    return () => `${this} ${this instanceof Holder} ${JSON.stringify(this)}`;
  }
}

const numbers = new Holder(3);
console.log(numbers.looks(numbers), numbers.text, numbers.later()());
const words = new Holder("w");
console.log(words.looks(new Holder("w")), words.text, words.later()());

class Tally {
  count = 0;

  toString(): string {
    return `Tally(${this.count})`;
  }

  add(by: number): string {
    this.count += by;
    console.log(this);
    console.log("tally", this);
    const text = `${this} ${typeof this} ${this instanceof Tally} ${Object.keys(this)} ${JSON.stringify(this)}`;
    this.count += 1;
    return text + " " + String(this);
  }

  get shown(): string {
    console.log(this);
    return `${this}`;
  }
}

const tally = new Tally();
console.log(tally.add(2), tally.shown);
console.log(tally.add(5), tally.count);

class Bare {
  private hits = 0;

  hit(): void {
    this.hits += 1;
    console.log(this);
  }
}

const bare = new Bare();
bare.hit();
bare.hit();

class Size {
  constructor(
    readonly width: number,
    readonly unit: string,
  ) {}

  toString(): string {
    return `${this.width}${this.unit}`;
  }

  looks(names: Record<string, number>): string {
    console.log(this);
    console.log("size", this, [this]);
    const asked = `${typeof this} ${this instanceof Size} ${"unit" in this}`;
    return `${asked} ${this} ${String(this)} ${names[String(this)] ?? -1} ${Object.keys(this)} ${JSON.stringify(this)}` + this;
  }

  get text(): string {
    console.log(this);
    return `${this} ${typeof this} ${Object.keys(this).length}`;
  }
}

const size = new Size(4, "px");
console.log(size.looks({ "4px": 7 }), size.text);
