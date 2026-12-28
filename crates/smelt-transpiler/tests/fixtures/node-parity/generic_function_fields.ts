// Function fields of a generic class: async ones, ones over lists of `T`, and those of an instance at `any`.
export {};

class Later<T> {
  value: T;
  later: (value: T) => Promise<T>;
  constructor(value: T) {
    this.value = value;
    this.later = async (given) => given;
  }
}
class Many<T> {
  all: (values: T[]) => Promise<T[]>;
  pair: (value: T) => [T, number];
  found: (values: T[]) => Promise<T | undefined>;
  constructor() {
    this.all = async (values) => values.slice().reverse();
    this.pair = (value) => [value, 1];
    this.found = async (values) => values.at(-1);
  }
}

interface Flags {
  on?: boolean;
  count: number;
}
class Rule<T> {
  value: T;
  set: (flags: Flags, value: T) => string;
  constructor(value: T, set: (flags: Flags, value: T) => string) {
    this.value = value;
    this.set = set;
  }
}
function mark(flags: Flags, value: number): string {
  flags.on = true;
  flags.count += value;
  return `${value} ${flags.count}`;
}
const rules: Rule<any>[] = [new Rule(3, mark), new Rule("x", (flags, value) => value + flags.count)];
for (const rule of rules) {
  const flags: Flags = { count: 1 };
  console.log(rule.set(flags, rule.value), flags.count, flags.on);
}
const one: Rule<any> = new Rule(5, mark);
console.log(one.set({ count: 2 }, 6), one.value);
const typed: Rule<number> = new Rule<number>(7, mark);
console.log(typed.set({ count: 0 }, typed.value));

async function main(): Promise<void> {
  const later = new Later<number>(3);
  console.log(await later.later(4), later.value);
  const many = new Many<string>();
  console.log(await many.all(["a", "b"]), many.pair("z"), await many.found(["a", "c"]), await many.found([]));
}
main();

// A field called in a closure, among other arguments.
class Paired<T> {
  all: (values: T[]) => Promise<T[]>;
  pair: (value: T) => [T, number];
  constructor() {
    this.all = async (values) => values;
    this.pair = (value) => [value, 1];
  }
}

const paired = new Paired<string>();
paired.all(["a", "b"]).then((values) => console.log(values.join(), paired.pair("z")));
