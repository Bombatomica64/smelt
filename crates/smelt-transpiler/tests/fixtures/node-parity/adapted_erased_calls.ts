// A function called as an erased value, with every number of arguments.
function call(f: unknown, ...args: unknown[]): unknown {
  return (f as (...all: unknown[]) => unknown)(...args);
}
const show = (value: unknown, other: unknown): string => `${value} ${other}`;
const optional = (a: string, b?: number): string => `${a}${b === undefined ? "-" : b}`;
const defaulted = (a: string, b: number = 5): string => `${a}${b}`;
const many = (a: string, ...rest: string[]): string => `${a}[${rest.join("|")}]`;
const generic = <T>(value: T, times?: number): T[] => (times === undefined ? [value] : [value, value]);
class Greeter {
  name: string;
  constructor(name: string) { this.name = name; }
  greet(word: unknown, mark?: string): string {
    return `${word} ${this.name}${mark ?? "."}`;
  }
}
const quiet = (value: string): void => {
  console.log("quiet", value);
};
function borrowed(run: (a: string, b?: number) => string): unknown {
  return call(run, "z");
}
console.log(call(show), call(show, 1), call(show, 1, null));
console.log(call(optional, "a"), call(optional, "a", 2), call(optional, "a", undefined));
console.log(call(defaulted, "a"), call(defaulted, "a", 2), call(defaulted, "a", undefined));
console.log(call(many, "a"), call(many, "a", "b", "c"));
console.log(call(generic, 1), call(generic, "x", 2), call(generic));
const greeter = new Greeter("Ada");
console.log(call(greeter.greet.bind(greeter), "hi"), call(greeter.greet.bind(greeter), "hi", "!"), call(greeter.greet.bind(greeter)));
console.log(call(quiet, "q"), borrowed(optional));
console.log(call((...all: number[]) => all.length, 1, 2, 3), call(() => null));
