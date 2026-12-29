// A generic class with an optional field, seen at wider type arguments, in a
// program that removes properties by a computed name.
abstract class Setter<T> {
  abstract value: T;
  priority?: number;
  note?: T;
  abstract describe(): string;
}

class NumberSetter extends Setter<number> {
  value: number;
  constructor(value: number, priority?: number) {
    super();
    this.value = value;
    if (priority !== undefined) this.priority = priority;
  }
  describe(): string {
    return `number ${this.value} at ${this.priority}`;
  }
}

class Box<T> {
  value: T;
  priority?: number;
  note?: T;
  constructor(value: T) {
    this.value = value;
  }
}

function show(setter: Setter<unknown>): string {
  return `${setter.describe()} priority=${setter.priority} note=${setter.note}`;
}

function raise(box: Box<unknown>, by: number): void {
  box.priority = (box.priority ?? 0) + by;
}

function drop(target: object, key: string): void {
  delete (target as any)[key];
}

const setters: Setter<any>[] = [new NumberSetter(1, 5), new NumberSetter(2)];
for (const setter of setters) console.log(show(setter));

const box = new Box<number>(3);
const wide: Box<unknown> = box;
raise(wide, 2);
console.log(box.priority, wide.priority);
wide.note = 9;
console.log(box.note, "note" in box, "priority" in wide);
drop(box, "priority");
console.log(box.priority, wide.priority, "priority" in box, "priority" in wide);
raise(wide, 4);
console.log(box.priority, "priority" in box);
drop(wide, "note");
console.log(box.note, wide.note, "note" in box, "note" in wide);
export {};
