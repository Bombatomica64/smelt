// A typed list handed to a slot whose type is a union with a list arm.
function grow<T>(items: T[], value: PropertyKey | T[]): number {
  if (typeof value === "object") {
    const list = value;
    list.push(items[0]);
    return list.length;
  }
  return items.length;
}

function addTo(target: string | unknown[] | null, value: unknown): void {
  if (Array.isArray(target)) {
    target.push(value);
  }
}

function addMaybe<T>(target: T[] | undefined, value: T): number {
  if (target === undefined) return -1;
  target.push(value);
  return target.length;
}

class Holder {
  held: number | unknown[];
  constructor(held: number | unknown[]) {
    this.held = held;
  }
  put(value: unknown): void {
    if (typeof this.held !== "number") this.held.unshift(value);
  }
}

const target = [1, 2];
console.log(grow([9], target), target.length, grow([9], "k"), target.join());
const names: string[] = ["a"];
addTo(names, "b");
addTo("text", "b");
addTo(null, "b");
names.push("c");
console.log(names.join(), names.length);
console.log(addMaybe(names, "d"), addMaybe<string>(undefined, "d"), names.join());
const flags: boolean[] = [true];
const holder = new Holder(flags);
holder.put(false);
flags.push(true);
holder.put(true);
console.log(flags.join(), flags.length);
let slot: number | unknown[] = target;
slot.push(7);
target.push(8);
console.log(slot.length, target.join(), slot === target);

// The slot is `unknown`; the callee narrows it to a list.
function addTested(value: unknown, item: unknown): void {
  if (Array.isArray(value)) value.push(item);
}
function addAsserted(value: unknown, item: unknown): void {
  const items = value as unknown[];
  items.push(item);
  items[0] = item;
}
const letters: string[] = ["a"];
addTested(letters, "b");
addAsserted(letters, "c");
letters.push("d");
console.log(letters.join(), letters.length);
