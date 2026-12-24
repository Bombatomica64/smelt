// A getter runs each time its property is read, also where the value it answers
// with decides nothing: a statement, a test whose outcome the type fixes, `typeof`.
const log: string[] = [];
class P {
  name = "p";
}
class Noisy {
  get part(): P {
    log.push("part");
    return new P();
  }
}
class Wrap {
  count = 1;
  readonly inner: Noisy;
  constructor(inner: Noisy) {
    this.inner = inner;
  }
  get noisy(): Noisy {
    log.push("noisy");
    return this.inner;
  }
}
function row(name: string, f: () => string | number | boolean): void {
  log.length = 0;
  const answer = f();
  console.log(name, answer, log.join() || "nothing");
}
const n = new Noisy();
const w = new Wrap(n);
row("statement", () => { n.part; return "ran"; });
row("asserted statement", () => { n.part!; return "ran"; });
row("not", () => !n.part);
row("asserted not", () => !n.part!);
row("if not", () => { if (!n.part) return "missing"; return "there"; });
row("if", () => { if (n.part) return "there"; return "missing"; });
row("ternary", () => (n.part ? "a" : "b"));
row("undefined", () => n.part === undefined);
row("null", () => n.part == null);
row("default", () => (n.part ?? new P()).name);
row("typeof", () => typeof n.part);
row("typeof object", () => typeof n.part === "object");
row("typeof defined", () => typeof n.part !== "undefined");
row("typeof of a field", () => typeof n.part.name === "string");
row("typeof nested", () => typeof w.noisy.part + typeof w.count);
function lazy(b: boolean): boolean {
  return b && typeof n.part === "object";
}
row("short circuit", () => lazy(false));
row("no short circuit", () => lazy(true));
function called(f: () => P): boolean {
  return typeof f() === "object";
}
row("typeof of a call", () => called(() => { log.push("f"); return new P(); }));
row("while", () => {
  let turns = 0;
  while (typeof n.part === "object" && turns < 3) turns++;
  return turns;
});
