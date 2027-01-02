// Fields that are plain values and fields that are not, in one shared object.

class Counter {
  count: number = 0;
  on: boolean = false;
  last: number | null = null;
  label: string;
  constructor(label: string) {
    this.label = label;
  }
  bump(by: number): number {
    this.count += by;
    this.on = !this.on;
    this.last = this.count;
    return this.count;
  }
}

function bumped(c: Counter): number {
  c.count = 100;
  return 1;
}

const counter = new Counter("a");
// The old value is read before the call that writes the field.
counter.count = counter.count + bumped(counter);
console.log(counter.count);
counter.count = bumped(counter) + counter.count;
console.log(counter.count);
const before = counter.count++;
const after = ++counter.count;
console.log(before, after, counter.count);
counter.count += bumped(counter);
console.log(counter.count);
counter.count *= counter.bump(2);
console.log(counter.count, counter.on, counter.last, counter.label);

// Everyone who holds the object sees the write.
const same = counter;
same.count = 7;
same.last = null;
same.label += "b";
console.log(counter.count, counter.last, counter.label);

// A closure and a setter write it in between.
class Dial {
  turns = 0;
  private raw = 1;
  get value(): number {
    this.turns++;
    return this.raw;
  }
  set value(next: number) {
    this.turns += 10;
    this.raw = next * 2;
  }
}
const dial = new Dial();
dial.value = dial.value + dial.value;
console.log(dial.value, dial.turns);
const spin = (): number => {
  dial.turns = 0;
  return 5;
};
dial.turns = dial.turns + spin();
console.log(dial.turns);

// Only plain values: there is nothing else to borrow.
interface Point {
  x: number;
  y: number;
  hidden?: boolean;
}
function shift(p: Point, by: number): Point {
  p.x += by;
  p.y -= by;
  return p;
}
const point: Point = { x: 1, y: 2 };
const moved = shift(point, 3);
console.log(point === moved, point.x, point.y, point.hidden);
moved.hidden = true;
console.log(JSON.stringify(point), Object.keys(point), point);
const copy: Point = { ...point, y: 9 };
copy.x = 0;
console.log(point, copy, structuredClone(point));

// A field of a type parameter may be anything.
class Slot<T> {
  value: T;
  reads = 0;
  constructor(value: T) {
    this.value = value;
  }
  read(): T {
    this.reads++;
    return this.value;
  }
}
const numbers = new Slot<number>(3);
const words = new Slot<string>("w");
numbers.value = numbers.read() + numbers.read();
words.value = words.read() + words.read();
console.log(numbers.value, numbers.reads, words.value, words.reads);

// A union of literals, a tuple and an optional number.
type Phase = "idle" | "busy" | "done";
interface Job {
  phase: Phase;
  range: [number, number];
  notes: string[];
  next: Job | null;
  code?: number;
}
function advance(job: Job): void {
  job.phase = job.phase === "idle" ? "busy" : "done";
  job.range = [job.range[1], job.range[0] + 1];
  job.code = (job.code ?? 0) + 1;
  job.notes.push(job.phase);
}
const job: Job = { phase: "idle", range: [1, 2], notes: [], next: null };
job.next = job;
advance(job);
advance(job.next);
console.log(job.phase, job.range, job.code, job.notes, job.next === job);
console.log(job);
delete job.code;
console.log("code" in job, job.code);

// The order of the properties is the order they were written in.
interface Mixed {
  b: number;
  a: string;
  d: boolean;
  c: number[];
}
const mixed: Mixed = { b: 1, a: "x", d: false, c: [1] };
mixed.b = 2;
mixed.d = true;
console.log(Object.keys(mixed), Object.values(mixed), Object.entries(mixed));
console.log(JSON.stringify(mixed));
for (const key in mixed) console.log(key);

// A callback reads and writes the object that a method of it walks.
class Sum {
  total = 0;
  parts: number[] = [];
  add(n: number): void {
    this.parts.push(n);
    this.parts.forEach((part) => {
      this.total += part;
    });
  }
}
const sum = new Sum();
sum.add(1);
sum.add(2);
console.log(sum.total, sum.parts.length);

// The same object behind a type with no properties.
const untyped: any = mixed;
untyped.b = untyped.b + 1;
mixed.b = mixed.b * 10;
console.log(untyped.b, mixed.b, untyped.d);
untyped.d = false;
console.log(mixed.d, mixed);
