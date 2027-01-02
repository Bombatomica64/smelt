// A subclass whose methods and getters answer other keys than those of its base, called
// through the base, without a written result type.
class Shape {
  size = 2;
  box() {
    return { side: this.size, name: "shape" };
  }
  get tag() {
    return { id: 1 };
  }
  same() {
    return { a: 1, b: "x" };
  }
  flip() {
    return { a: 1, b: 2 };
  }
  async late() {
    return { at: 1 };
  }
}
class Wide extends Shape {
  box() {
    return { side: this.size, name: "wide", extra: true };
  }
  get tag() {
    return { id: 2, more: [1] };
  }
  same() {
    return { a: 2, b: "y" };
  }
  flip() {
    return { b: 4, a: 3 };
  }
  async late() {
    return { at: 2, by: "w" };
  }
}
class Widest extends Wide {
  box() {
    return { side: 0, name: "widest", extra: false, last: 1 };
  }
}
const show = (value: unknown): string => JSON.stringify(value) ?? "none";
async function all(): Promise<void> {
  const shapes: Shape[] = [new Shape(), new Wide(), new Widest()];
  for (const shape of shapes) {
    console.log(show(shape.box()), show(shape.tag), show(shape.same()));
    console.log(show(shape.flip()), show(await shape.late()));
  }
}
void all();
