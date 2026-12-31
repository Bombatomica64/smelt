// `accessor` fields, decorated and not.
const log: string[] = [];
function logged<T>(value: ClassAccessorDecoratorTarget<any, T>, context: ClassAccessorDecoratorContext<any, T>): ClassAccessorDecoratorResult<any, T> {
  const name = String(context.name);
  return {
    get() { log.push(`get ${name}`); return value.get.call(this); },
    set(v) { log.push(`set ${name} ${v}`); value.set.call(this, v); },
    init(v) { log.push(`init ${name} ${v}`); return v; },
  };
}
function doubled(value: ClassAccessorDecoratorTarget<any, number>, _context: ClassAccessorDecoratorContext) {
  return { get(this: any): number { return value.get.call(this) * 2; } };
}
function onlyNoted(_value: unknown, context: ClassAccessorDecoratorContext): void { log.push(`${context.kind} ${String(context.name)} ${context.static}`); }
class Box {
  accessor plain = 1;
  static accessor shared = "s";
  accessor bare: string | undefined;
  accessor list: number[] = [1];
  @logged accessor size = 3;
  @doubled @logged accessor pair: number = 4;
  @onlyNoted accessor seen = true;
  @logged static accessor made = 5;
  @logged accessor #inner = 6;
  inner(): number { this.#inner += 1; return this.#inner; }
}
const box = new Box();
box.plain += 2; Box.shared += "!"; box.list.push(2);
console.log(box.plain, Box.shared, box.bare, box.list.length); box.bare = "now"; console.log(box.bare);
box.size = 8; console.log(box.size, box.pair, box.seen); box.pair = 7; console.log(box.pair);
Box.made += 1; console.log(Box.made, box.inner());
console.log("size" in box, Object.keys(box).length, new Box().size);
class Sub extends Box { more(): number { return this.size + this.pair; } }
console.log(new Sub().more());
console.log(log.join("; "));
export {};
