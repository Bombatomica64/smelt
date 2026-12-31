// Decorated getters and setters stay accessors.
type Getter<T> = (this: any) => T;
const log: string[] = [];
function counted(value: Getter<number>, context: ClassGetterDecoratorContext): Getter<number> {
  return function (this: any): number { log.push(`get ${String(context.name)}`); return value.call(this) * 2; };
}
function clamped(max: number) {
  return function (value: (this: any, v: number) => void, _context: ClassSetterDecoratorContext) {
    return function (this: any, v: number): void { log.push(`set ${v}`); value.call(this, Math.min(v, max)); };
  };
}
function watched(_value: Function, context: ClassGetterDecoratorContext | ClassSetterDecoratorContext): void { log.push(`${context.kind} ${String(context.name)}`); }
class Dial {
  static #made = 7;
  #level = 1;
  @counted get level(): number { return this.#level; }
  @clamped(10) set level(v: number) { this.#level = v; }
  @watched @counted get double(): number { return this.#level * 2; }
  @watched set quiet(v: number) { this.#level = v; }
  @counted static get made(): number { return Dial.#made; }
  @clamped(3) static set made(v: number) { Dial.#made = v; }
}
class Knob extends Dial { get both(): number { return this.level + super.double; } }
const d = new Dial();
console.log(d.level, d.double); d.level = 50; console.log(d.level); d.level += 1; console.log(d.level); d.quiet = 4; console.log(d.level);
console.log(Dial.made); Dial.made = 9; console.log(Dial.made);
const k = new Knob(); k.level = 3; console.log(k.both, k.level, "level" in k, Object.keys(k).length);
console.log(log.join("; "));
export {};
