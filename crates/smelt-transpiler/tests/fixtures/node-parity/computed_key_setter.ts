// A store under a computed key calls the setter of the property it names.
let log = "";
class Shape {
  size = 2;
  #area = 1;
  get area(): number { return this.#area; }
  set area(wanted: number) { log += `set${wanted} `; this.#area = wanted; }
}
class Square extends Shape { side = 3; }
function put(shape: Shape, key: "size" | "area", value: number) { shape[key] = value; }
const shape = new Shape();
put(shape, "area", 9);
put(shape, "size", 4);
console.log(log, shape.area, shape.size);

// The value has the type of the property the key names.
class Label {
  #text = "x";
  width = 1;
  get text(): string { return this.#text; }
  set text(wanted: string) { this.#text = `${wanted}!`; }
}
function store<K extends "text" | "width">(label: Label, key: K, value: Label[K]) { label[key] = value; }
const label = new Label();
store(label, "text", "q");
store(label, "width", 6);
console.log(label.text, label.width);

// An inherited one, and one of each class of a union.
const square = new Square();
const keys: ("size" | "area")[] = ["area", "size"];
for (const key of keys) square[key] = 11;
console.log(square.size, square.area, log);
class Circle {
  radius = 1;
  get area(): number { return this.radius * 3; }
  set area(wanted: number) { this.radius = wanted / 3; }
}
function resize(shape: Square | Circle, key: "area") { shape[key] = 12; }
const circle = new Circle();
resize(square, "area");
resize(circle, "area");
console.log(square.area, circle.radius);

// What the setter throws is caught around the store.
class Checked {
  value = 0;
  get positive(): number { return this.value; }
  set positive(wanted: number) {
    if (wanted < 0) throw new Error("negative");
    this.value = wanted;
  }
}
function keep(checked: Checked, key: "positive" | "value", wanted: number) { checked[key] = wanted; }
const checked = new Checked();
try { keep(checked, "positive", -1); } catch (error) { console.log((error as Error).message); }
keep(checked, "positive", 5);
console.log(checked.value);

// A member of a union with only a getter refuses the store, and the other takes it.
class Sealed { size = 1; get area(): number { return 7; } }
function grow<K extends "size" | "area">(shape: Square | Sealed, key: K, value: (Square | Sealed)[K]): string {
  try { shape[key] = value; } catch (error) { return `${(error as Error).name}: ${(error as Error).message}`; }
  return "stored";
}
const sealed = new Sealed();
console.log(grow(square, "area", 21), grow(square, "size", 5), square.area, square.size);
console.log(grow(sealed, "area", 22), grow(sealed, "size", 6), sealed.area, sealed.size);

export {};
