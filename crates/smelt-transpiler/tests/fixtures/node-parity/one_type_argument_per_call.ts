// One type argument per call: `T` is what the checker says, and each argument
// is converted to its parameter at that `T`.
type Wide = number | string;

class Box<T> {
  value: T;
  constructor(value: T) {
    this.value = value;
  }
  get(): T {
    return this.value;
  }
  set(value: T): void {
    this.value = value;
  }
}
class WideBox extends Box<Wide> {}
class IntBox extends Box<number> {}

function putMap<T>(target: Map<string, T>, key: string, value: T): void {
  target.set(key, value);
}
function putRecord<T>(target: Record<string, T>, key: string, value: T): void {
  target[key] = value;
}
function putSet<T>(target: Set<T>, value: T): void {
  target.add(value);
}
function putBox<T>(target: Box<T>, value: T): void {
  target.value = value;
}
function putList<T>(target: T[], value: T): T[] {
  if (target.length > 3) {
    throw new Error("full");
  }
  target.push(value);
  return target;
}
function fill<T, U>(target: Array<T | U>, value: U, start: number = 0): Array<T | U> {
  for (let i = start; i < target.length; i++) {
    target[i] = value;
  }
  return target;
}
function unbox<T>(box: Box<T>): T {
  return box.get();
}
function either<T>(first: T, second: T, takeFirst: boolean): T {
  return takeFirst ? first : second;
}

// The container and the value beside it disagree about `T`; the callee writes
// the caller's own container.
const map = new Map<string, Wide>();
putMap(map, "a", 1);
putMap(map, "b", "z");
console.log(map.size, map.get("a"), map.get("b"));

const record: Record<string, Wide> = {};
putRecord(record, "a", 1);
putRecord(record, "b", "z");
console.log(JSON.stringify(record));

const set = new Set<Wide>();
putSet(set, 1);
putSet(set, "z");
console.log(set.size, set.has(1), set.has("z"));

const box = new Box<Wide>(1);
putBox(box, "z");
console.log(box.value);

const list: Wide[] = [1];
const same = putList(list, "s");
same.push(2);
putList(list, 3);
console.log(list.length, same === list, list[1]);
try {
  putList(list, "over");
} catch (error) {
  console.log((error as Error).message, list.length);
}

// A list of the callee's own union, whose first parameter stays erased.
const whole: Wide[] = [1, 2];
console.log(fill(whole, "x") === whole, whole.join());
const tail: Wide[] = [1, 2];
fill(tail, "x", 1);
console.log(tail.join());

// The receiver decides a class's parameter, inherited or not.
const wide = new WideBox(1);
wide.set("a");
console.log(wide.value);
console.log(unbox(new Box(2.5)), unbox<number>(new IntBox(5)));

// Stated by the caller, where the values alone say less.
console.log(either<Wide>(1, "b", true), either<Wide>(1, "b", false));
const shared = [1];
console.log(either<Wide | number[]>(shared, "b", true) === shared);

// A list of another element type is never handed over as a converted copy.
function append<T>(target: T[], extra: T): number {
  target.push(extra);
  return target.length;
}
function appendAll<T>(target: T[], source: T[]): number {
  target.push(...source);
  return target.length;
}
const narrow: number[] = [1];
console.log(append<Wide>(narrow, 7), narrow.length, narrow[1]);
const receiver: Wide[] = ["w"];
console.log(appendAll<Wide>(receiver, narrow), receiver.join());
