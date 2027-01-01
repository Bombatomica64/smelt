// Texts of several pieces, and what may change a piece before the text is made.

type Level = "low" | "high";

class Counter {
  label = "c";
  count = 0;
  next(): string {
    this.count += 1;
    this.label = this.label + "!";
    return "n" + this.count;
  }
  get name(): string {
    this.count += 10;
    return "got" + this.count;
  }
  shown(): string {
    return `${this.label}:${this.count}:${this.label}`;
  }
  // The label is read before the call that changes it, and after it.
  around(): string {
    return `${this.label}-${this.next()}-${this.label}-${this.count}`;
  }
  byGetter(): string {
    return `${this.count}/${this.name}/${this.count}`;
  }
  keep(a: string, b: string): void {
    this.label = `${a}+${this.label}+${b}`;
  }
}

class Shown {
  log: string[];
  constructor(log: string[]) {
    this.log = log;
  }
  toString(): string {
    this.log.push("shown");
    return "S" + this.log.length;
  }
}

function pad(value: number, width: number): string {
  return `${value}`.padStart(width, "0");
}

function stamp(hours: number, minutes: number): string {
  return `${pad(hours, 2)}:${pad(minutes, 2)}`;
}

function kinds(n: number, yes: boolean, big: bigint, level: Level, some?: string, none: string | null = null): string {
  return `${n}|${yes}|${big}|${level}|${some}|${none}|${n * 2}`;
}

function nested(a: string, b: string): string {
  return `<${`(${a},${b})`}>` + ("[" + b + "]");
}

function itself(a: string): string {
  const twice = a + "-" + a + "-" + a;
  return twice + "." + twice.length;
}

function empty(a: string): string[] {
  return [`${a}`, `${""}${a}${""}`, `${""}${""}`, "" + a + ""];
}

function units(codes: number[]): string {
  let out = "";
  for (const code of codes) {
    out += `<${String.fromCharCode(code)}>`;
    out = `${String.fromCharCode(code)}${out}${String.fromCharCode(code)}`;
  }
  return out;
}

function written(a: string): string {
  let text = a;
  const change = (to: string): string => {
    const before = text;
    text = to;
    return before;
  };
  const line = `${text}|${change("x")}|${text}|${change("y")}|${text}`;
  return `${line}|${text}`;
}

function grown(parts: string[]): string {
  let out = "";
  for (const part of parts) {
    out = out + part + ";" + part.length + ";";
  }
  return parts.reduce((all, part) => all + part + ",", out + "=");
}

function branches(a: string, flag: boolean): string {
  return `${a}${flag ? `+${a}` : ""}${flag && a ? "yes" : "no"}`;
}

function thrown(a: string): string {
  const fail = (): string => {
    throw new Error(`no ${a}!`);
  };
  let seen = "start";
  try {
    seen = `${seen} ${fail()} end`;
  } catch (error) {
    seen = `${seen}, ${(error as Error).message}, ${a}`;
  }
  return seen;
}

async function waited(a: string): Promise<string> {
  const later = async (text: string): Promise<string> => `${text}~${text}`;
  return `${a}:${await later(a)}:${a}`;
}

function money(values: number[]): string[] {
  return values.map((value) => `${value.toFixed(2)} € (${value.toFixed(0)}, ${value.toFixed(10)})`);
}

function generic<T extends { id: string }>(item: T, index: number): string {
  return `${item.id}#${index}#${item.id}`;
}

const counter = new Counter();
console.log(counter.shown());
console.log(counter.around());
console.log(counter.shown());
console.log(counter.byGetter());
counter.keep("l", "r");
console.log(counter.shown());

const log: string[] = [];
const shown = new Shown(log);
console.log(`${log.length}${shown}${log.length}${shown}${log.length}`);

console.log(stamp(7, 5), stamp(23, 59));
console.log(kinds(1.5, true, 12345678901234567890n, "high", "s"));
console.log(kinds(-0, false, -1n, "low"));
console.log(nested("a", "b"));
console.log(itself("é😀"));
console.log(JSON.stringify(empty("z")));
console.log(JSON.stringify(units([65, 0xd83d, 0xde00, 0x20ac])));
console.log(written("first"));
console.log(grown(["a", "bc", ""]));
console.log(branches("q", true), branches("", true), branches("w", false));
console.log(thrown("more"));
console.log(money([0, 1.005, 2.5, -3.14159, 1e21, NaN, Infinity, 1234567.891]).join("\n"));
console.log(generic({ id: "g", other: 1 }, 3));
waited("w").then((text) => console.log(text));
