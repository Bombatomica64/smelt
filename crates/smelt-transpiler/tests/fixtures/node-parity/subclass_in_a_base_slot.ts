// A subclass instance keeps its own fields in a slot of its base class.
export {};

class Shape {
  name: string;
  constructor(name: string) { this.name = name; }
}
class Circle extends Shape {
  radius: number;
  constructor(name: string, radius: number) { super(name); this.radius = radius; }
}
function radiusOf(shape: Shape): number {
  return shape instanceof Circle ? shape.radius : -1;
}

// Each class below reaches its base through one kind of slot only.
class ItemBase { constructor(readonly n: number) {} }
class Item extends ItemBase { constructor(n: number, readonly extra: number) { super(n); } }
function inAList(): string {
  const items: ItemBase[] = [new ItemBase(0), new Item(1, 10)];
  items.push(new Item(2, 20));
  items.unshift(new Item(3, 30));
  items[1] = new Item(4, 40);
  const more: Item[] = [new Item(5, 50)];
  items.push(...more);
  return items.concat(more).map((item) => (item instanceof Item ? item.extra : -1)).join();
}

class EntryBase { constructor(readonly n: number) {} }
class Entry extends EntryBase { constructor(n: number, readonly extra: number) { super(n); } }
function inAMap(): string {
  const entries = new Map<string, EntryBase>();
  entries.set("a", new Entry(1, 10));
  entries.set("b", new Entry(2, 20));
  const record: Record<string, EntryBase> = { c: new Entry(3, 30) };
  record["d"] = new Entry(4, 40);
  return [...entries.values(), ...Object.values(record)]
    .map((entry) => (entry as Entry).extra)
    .join();
}

class MemberBase { constructor(readonly n: number) {} }
class Member extends MemberBase { constructor(n: number, readonly extra: number) { super(n); } }
function inASet(): number {
  let total = 0;
  for (const member of new Set<MemberBase>([new Member(1, 10)])) {
    total += (member as Member).extra;
  }
  return total;
}

class HeldBase { constructor(readonly n: number) {} }
class Held extends HeldBase { constructor(n: number, readonly extra: number) { super(n); } }
class Holder { constructor(readonly held: HeldBase) {} }
function inAField(): number {
  return (new Holder(new Held(1, 10)).held as Held).extra;
}

class PartBase { constructor(readonly n: number) {} }
class Part extends PartBase { constructor(n: number, readonly extra: number) { super(n); } }
function inALiteral(): number {
  const whole: { part: PartBase } = { part: new Part(1, 10) };
  return (whole.part as Part).extra;
}

class MadeBase { constructor(readonly n: number) {} }
class Made extends MadeBase { constructor(n: number, readonly extra: number) { super(n); } }
function make(): MadeBase { return new Made(1, 10); }

class ClosureBase { constructor(readonly n: number) {} }
class ClosureSub extends ClosureBase { constructor(n: number, readonly extra: number) { super(n); } }
function throughAClosure(): number {
  const build: () => ClosureBase = () => new ClosureSub(1, 10);
  return (build() as ClosureSub).extra;
}

class CallbackBase { constructor(readonly n: number) {} }
class CallbackSub extends CallbackBase { constructor(n: number, readonly extra: number) { super(n); } }
function throughACallback(): string {
  const read = (value: CallbackBase): number => (value instanceof CallbackSub ? value.extra : -1);
  return [new CallbackSub(1, 10)].map(read).join();
}

class ChoiceBase { constructor(readonly n: number) {} }
class Choice extends ChoiceBase { constructor(n: number, readonly extra: number) { super(n); } }
function throughADefault(value: ChoiceBase | undefined): number {
  const kept: ChoiceBase = value ?? new Choice(1, 10);
  return kept instanceof Choice ? kept.extra : -1;
}

class UnionBase { constructor(readonly n: number) {} }
class UnionSub extends UnionBase { constructor(n: number, readonly extra: number) { super(n); } }
function throughAUnion(value: UnionBase | string): number {
  return value instanceof UnionSub ? value.extra : -1;
}

class BoxedBase { constructor(readonly n: number) {} }
class Boxed extends BoxedBase { constructor(n: number, readonly extra: number) { super(n); } }
class Box<T> { constructor(readonly value: T) {} }
function throughATypeArgument(): number {
  const box = new Box<BoxedBase>(new Boxed(1, 10));
  return (box.value as Boxed).extra;
}

// A base method hands out `this`, which is the subclass's instance.
class Node_ {
  constructor(readonly n: number) {}
  listed(): Node_[] { return [this]; }
}
class Leaf extends Node_ { constructor(n: number, readonly extra: number) { super(n); } }

// One object behind both names.
function shared(): void {
  const circle = new Circle("one", 1);
  const shape: Shape = circle;
  const shapes: Shape[] = [circle];
  shape.name = "two";
  circle.radius = 7;
  console.log(circle.name, radiusOf(shape), radiusOf(shapes[0]), shape === circle, shapes[0] === shape);
  (shapes[0] as Circle).radius = 8;
  console.log(circle.radius, (shape as Circle).radius);
}

class PlainBase { constructor(readonly n: number) {} }
class Plain extends PlainBase { constructor(n: number, readonly extra: number) { super(n); } }
function printed(): void {
  const value: PlainBase = new Plain(1, 5);
  console.log(value);
  console.log([value]);
  console.log(JSON.stringify(value), Object.keys(value).join(), (value as Plain).extra);
}

const variable: Shape = new Circle("variable", 1);
console.log(radiusOf(variable), radiusOf(new Circle("argument", 2)), radiusOf(new Shape("plain")));
console.log(inAList(), inAMap(), inASet());
console.log(inAField(), inALiteral(), (make() as Made).extra);
console.log(throughAClosure(), throughACallback(), throughADefault(undefined));
console.log(throughAUnion(new UnionSub(1, 10)), throughAUnion("text"), throughATypeArgument());
console.log((new Leaf(1, 10).listed()[0] as Leaf).extra);
shared();
printed();
