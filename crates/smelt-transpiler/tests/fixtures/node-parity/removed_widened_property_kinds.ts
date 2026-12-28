// Optional properties of every kind on a generic class seen at wider arguments.
class Slot<T> {
  value: T;
  list?: T[];
  pick?: (value: T) => T;
  pair?: { left: T; right: number };
  constructor(value: T) {
    this.value = value;
  }
  keys(): string {
    return Object.keys(this).join(",");
  }
}

function forget(target: object, key: string): void {
  delete (target as any)[key];
}

function look(slot: Slot<unknown>): string {
  const flags = ["list" in slot, "pick" in slot, "pair" in slot].join(" ");
  return `${flags} ${slot.list?.length} ${slot.pick?.(slot.value)} ${slot.pair?.left} [${slot.keys()}]`;
}

const slot = new Slot<number>(4);
const wide: Slot<unknown> = slot as Slot<any>;
console.log(look(slot as Slot<any>));
slot.list = [1, 2, 3];
slot.pick = (value) => value * 2;
slot.pair = { left: 7, right: 8 };
console.log(look(slot as Slot<any>));
console.log({ ...wide }.pair?.right);
for (const key of ["list", "pick", "pair"]) {
  forget(wide, key);
  console.log(key, look(slot as Slot<any>), key in slot);
}
slot.pair = { left: 1, right: 2 };
console.log(look(wide));
export {};
