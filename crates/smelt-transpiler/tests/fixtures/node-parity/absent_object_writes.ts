// The object of a write is held first and checked last: the key and the value
// run before Node throws, and assigning the parameter there changes nothing.
interface Labelled {
  name: string;
  count: number;
}

let ran: string[] = [];

function trace<T>(label: string, value: T): T {
  ran.push(label);
  return value;
}

function writeName(p: Labelled): string {
  p.name = trace("value", "new");
  return p.name;
}

function writeByKey(p: Labelled): string {
  p[trace<"name">("key", "name")] = trace("value", "keyed");
  return p.name;
}

function addCount(p: Labelled): string {
  p.count += trace("value", 2);
  return `${p.count}`;
}

function replaceWhileWriting(p: Labelled, q: Labelled): string {
  p.name = ((p = q), trace("value", "old"));
  return p.name;
}

function writeInTry(p: Labelled): string {
  try {
    p.name = trace("value", "tried");
    return p.name;
  } catch (error) {
    return (error as Error).name;
  }
}

function report(label: string, run: () => string): void {
  ran = [];
  let answer: string;
  try {
    answer = run();
  } catch (error) {
    answer = (error as Error).name;
  }
  console.log(label, answer, ran.join());
}

const missing: any = null;
const unset: any = undefined;
const labelled: any = { name: "first", count: 1 };
const other: any = { name: "other", count: 5 };
for (const value of [missing, unset, labelled]) {
  report("write", () => writeName(value));
  report("key", () => writeByKey(value));
  report("add", () => addCount(value));
  report("replace", () => replaceWhileWriting(value, other));
  report("try", () => writeInTry(value));
}
console.log(labelled.name, other.name);

// A union written in place, read inside a `try`.
function readUnion(p: { a: true } | { a?: boolean }): string {
  try {
    return String(p.a);
  } catch (error) {
    return (error as Error).name;
  }
}
const flagged: any = { a: true };
console.log(readUnion(missing), readUnion(unset), readUnion(flagged), readUnion({}));

export {};
