// Overloads a call cannot tell apart before its callback argument is typed
// (`(x) => ..` fits both), returning one class at different type arguments.

// `T` is stored: `Box<number>` and `Box<string>` hold different values.
class Box<T> {
  value: T;
  label: string;
  constructor(value: T, label: string) {
    this.value = value;
    this.label = label;
  }
}

interface Make {
  (f: (x: number) => number): Box<number>;
  (f: (x: number) => number, scale?: number): Box<string>;
}

function makeImpl(f: (x: number) => number, scale?: number): Box<number> | Box<string> {
  if (scale === undefined) {
    return new Box(f(1), "num");
  }
  return new Box(String(f(scale)), "str");
}

// `Meta` is type-level only: no field holds it.
class Tagged<Meta> {
  names: string[];
  constructor(names: string[]) {
    this.names = names;
  }
  tag(name: string): Tagged<Meta> {
    return new Tagged<Meta>([...this.names, name]);
  }
}

interface Use {
  (name: string, handler: (input: string) => string): Tagged<number>;
  (name: string, ...handlers: ((input: string) => string)[]): Tagged<string>;
}

function useImpl(name: string, ...handlers: ((input: string) => string)[]): Tagged<number> | Tagged<string> {
  const names = handlers.map((handler) => handler(name));
  return new Tagged<number>(names);
}

const make = makeImpl as Make;
const made = make((x) => x + 1);
console.log(made.label, made.value);

const use = useImpl as Use;
const used = use("route", (input) => input.toUpperCase());
console.log(used.tag("next").names.join(","));
const both = use("pair", (input) => input + "1", (input) => input + "2");
console.log(both.names.length, both.names.join("|"));

// A write through the joined handle reaches the object the call built.
made.value = 41;
console.log(made.label, made.value);

// Three overloads of one class; the implementation builds `Box<unknown>`.
interface Mk {
  (k: "n", x: number): Box<number>;
  (k: "s", x: string): Box<string>;
  (k: string, x: unknown): Box<unknown>;
}
const mk: Mk = ((k: string, x: unknown) => new Box(x, k)) as Mk;
const a = mk("n", 4);
console.log(a.value);
a.value = 9;
console.log(a.value, a.label);
