// Getters and functions declared in functions, without a written result type.
class Shape {
  size = 2;
  get box() {
    return { side: this.size, name: "shape" };
  }
  get held() {
    const made = { side: this.size, name: "held" };
    made.side += 1;
    return made;
  }
  get either() {
    return this.size > 2 ? { side: 1, name: "big" } : undefined;
  }
  get order() {
    return this.size > 2 ? { a: 1, b: 2 } : { b: 2, a: 1 };
  }
  get make() {
    return () => ({ made: this.size });
  }
  get rows() {
    return [1, 2].map((n) => ({ n, size: this.size }));
  }
  static get one() {
    return { unit: 1 };
  }
}
class Wide extends Shape {
  size = 3;
  get box() {
    return { side: this.size, name: "wide", extra: true };
  }
}
interface HasBox {
  box: { side: number };
}
function read(from: HasBox): string {
  return Object.keys(from.box).join() + from.box.side;
}
for (const shape of [new Shape(), new Wide()]) {
  console.log(
    JSON.stringify(shape.box),
    shape.box === shape.box,
    read(shape),
    JSON.stringify(shape.held),
  );
  console.log(
    shape.either?.name,
    JSON.stringify(shape.order),
    shape.make().made,
    JSON.stringify(shape.rows),
  );
  const kept = shape.box;
  kept.side = 9;
  const loose = kept as any;
  loose.added = "x";
  console.log(JSON.stringify(kept), JSON.stringify(shape.box));
}
console.log(Shape.one.unit);
const literal = {
  base: 4,
  get twice() {
    return { value: this.base * 2, label: "twice" };
  },
};
console.log(literal.twice.value, JSON.stringify(literal.twice));
function outer(limit: number): string {
  function row(i: number) {
    return { i, text: "r" + i };
  }
  function maybe(i: number) {
    if (i > 1) {
      return undefined;
    }
    return { i };
  }
  function down(i: number): number {
    return i === 0 ? 0 : down(row(i - 1).i) + 1;
  }
  function nested(i: number) {
    return { at: row(i), rest: i > 0 ? [row(i - 1)] : [] };
  }
  async function later(i: number) {
    return { i, late: true };
  }
  const first = row(limit);
  const same = first;
  same.i += 1;
  void later(1).then((done) => {
    console.log("later", JSON.stringify(done));
  });
  return [
    first.i,
    first.text,
    maybe(1)?.i,
    maybe(2) === undefined,
    down(3),
    JSON.stringify(nested(1)),
  ].join(" ");
}
console.log(outer(2));
function hoisted(): string {
  return early(1).name;
  function early(n: number) {
    return { name: "early" + n };
  }
}
console.log(hoisted());
