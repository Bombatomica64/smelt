// A field's decorator with declared types, and `this` in what it answers.
interface Named { name: string }
function upper<This extends Named, V extends string>(_value: undefined, context: ClassFieldDecoratorContext<This, V>) {
  return function (this: This, value: V): V { return `${this.name}:${String(context.name)}:${value}` as V; };
}
function lazy<T>(make: () => T) { return function (_value: undefined, _context: ClassFieldDecoratorContext) { return (_old: T | undefined): T => make(); }; }
class Person { name = "ada"; @upper title: string = "dr"; @lazy(() => [1, 2]) list?: number[]; @lazy(() => ({ deep: { x: 1 } })) opts: { deep: { x: number } } | undefined; }
const p = new Person();
console.log(p.title, p.list?.length, p.opts?.deep.x);
p.list?.push(3); p.opts = undefined;
console.log(p.list?.join("-"), p.opts, new Person().list?.length);
class Cell<T> { accessor value: T; constructor(value: T) { this.value = value; } map<U>(f: (v: T) => U): Cell<U> { return new Cell(f(this.value)); } }
const cell = new Cell(2).map((v) => `n${v}`); cell.value += "!"; console.log(cell.value, new Cell([1]).value.length);
export {};
