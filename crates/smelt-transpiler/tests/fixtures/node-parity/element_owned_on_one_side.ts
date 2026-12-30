// An element that one side of a branch needs for itself, and the other only looks at.
type Row = { age: number; name: string };
type Pick = ((row: Row) => unknown) | "age" | "name";

const row: Row = { age: 7, name: "ann" };

// The same question asked twice: the answer is known the second time.
function twice(a: any, b: any, keys: Pick[]): unknown[] {
  const found: unknown[] = [];
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i];
    const isFunction = typeof key === "function";
    const left = isFunction ? key(a) : a[key];
    const right = isFunction ? key(b) : b[key];
    found.push(left, right);
  }
  return found;
}
console.log(twice(row, { age: 1, name: "bob" }, ["age", (it) => it.name.length, "name"]));

// The list is written by the function it holds, through the name of its owner.
const keys: Pick[] = ["name"];
keys.push((it) => {
  keys[1] = "age";
  return it.name + keys.length;
});
keys.push((it) => {
  keys.pop();
  keys.pop();
  return it.age;
});
console.log(twice(row, row, keys), keys.length, keys[1]);

// Each kind of write, on one side, with the element needed after it.
function changed(words: string[], how: string): string[] {
  const seen: string[] = [];
  const other = words;
  for (let i = 0; i < words.length; i++) {
    const word = words[i];
    if (word.startsWith(how)) {
      if (how === "set") other[i] = "gone";
      else if (how === "cut") other.splice(i, 1);
      else if (how === "end") other.length = i;
      else if (how === "add") other.unshift("first");
      seen.push(word + "!" + word.length);
      if (how === "add") break;
    } else {
      seen.push(word.toUpperCase());
    }
  }
  return seen;
}
for (const how of ["set", "cut", "end", "add"]) {
  const words = ["one", how + "-a", "two", how + "-b"];
  console.log(how, changed(words, how), words);
}

// A throw on one side, before and after the write.
function guarded(words: string[], at: number): string {
  const word = words[at];
  try {
    if (word.length > 3) {
      words[at] = "short";
      if (word === "throws") throw new Error(word);
      return word + words[at];
    }
    return `${word.length}: ${word}`;
  } catch (error) {
    words.push((error as Error).message);
    return "caught " + words.length;
  }
}
const thrown = ["abc", "throws", "longer"];
console.log(guarded(thrown, 0), guarded(thrown, 1), guarded(thrown, 2), thrown);

// A loop within the side that writes.
function inner(words: string[]): string {
  let text = "";
  for (let i = 0; i < 3; i++) {
    const word = words[i];
    if (i === 1) {
      for (let j = 0; j < 2; j++) {
        words[i] = words[i] + j;
        text += word + words[i] + ",";
      }
    } else {
      text += ";" + word;
    }
  }
  return text;
}
console.log(inner(["a", "b", "c"]));

// Past both sides the element is needed again.
function after(words: string[]): string {
  let text = "";
  for (let i = 0; i < 2; i++) {
    const word = words[i];
    if (i === 0) words[0] = "new";
    else text += word;
    text += word + words[0] + " ";
  }
  return text;
}
console.log(after(["x", "y"]));

// A record, a function and a text in one list. The record is the same one afterwards.
type Step = { count: number; label: string } | ((n: number) => number) | string;
function run(steps: Step[]): string[] {
  const log: string[] = [];
  for (let i = 0; i < steps.length; i++) {
    const step = steps[i];
    const isRecord = typeof step === "object";
    if (isRecord) {
      steps[i] = "used";
      step.count += 1;
      log.push(step.label + step.count);
    } else if (typeof step === "function") {
      log.push("f" + step(i));
    } else {
      log.push("t" + step.length);
    }
  }
  return log;
}
const shared = { count: 1, label: "r" };
const steps: Step[] = [shared, "text", (n) => n * 10, shared];
console.log(run(steps), shared, steps.length, steps[0], steps[3]);

// A closure reads a list it is given from outside.
type By = ((row: Row) => any) | "age" | "name";
function comparator(by: By[]): (a: any, b: any) => number {
  return (a, b) => {
    for (let i = 0; i < by.length; i++) {
      const key = by[i];
      const isFunction = typeof key === "function";
      const left = isFunction ? key(a) : a[key];
      const right = isFunction ? key(b) : b[key];
      if (left !== right) return left < right ? -1 : 1;
    }
    return 0;
  };
}
const by: By[] = [];
by.push((it) => {
  if (by.length < 2) by.push("name");
  return it.age;
});
const people = [row, { age: 1, name: "zed" }, { age: 7, name: "abe" }, { age: 1, name: "cat" }];
console.log(people.sort(comparator(by)).map((it) => it.name), by.length);

// No other side at all, and sides that leave the turn at once.
function picked(from: any, wanted: string[]): any {
  const out: any = wanted;
  for (const key of wanted) {
    if (key in from) {
      out[0] = "changed";
      out.at(-1) !== "end" && out.push(from[key] + key, "end");
    }
  }
  return out;
}
console.log(picked({ a: 1, bb: 2 }, ["a", "c", "bb"]));

function leaving(words: string[], how: string): string {
  let text = "";
  for (let i = 0; i < words.length; i++) {
    const word = words[i];
    if (word === "skip") continue;
    if (word === "stop") break;
    if (word.length > how.length) {
      words.push("skip");
      text += word + words.length;
      if (words.length > 12) return text + word;
    } else if (word !== how) {
      text += ".";
    }
  }
  return text + words.length;
}
console.log(leaving(["aa", "skip", "b", "cc", "stop", "dd"], "x"), leaving(["long", "x"], "x"));

// The list is made in the loop that takes elements out of it.
function split(lines: string[]): string {
  let text = "";
  for (const line of lines) {
    const parts = line.split(",");
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      if (part.startsWith("+")) {
        parts.push(part.slice(1));
        text += `(${part})`;
      } else {
        text += `[${part}]`;
      }
    }
    text += parts.length;
  }
  return text;
}
console.log(split(["a,+b", "+c,d,+e", ""]));

// The list is what a call gives back and keeps, and its element is only looked at.
interface Reading {
  k: number;
  name: string;
  tags: string[];
}
const kept: Reading[][] = [];
function sorted(readings: Reading[]): Reading[] {
  const made = [...readings].sort((left, right) => left.k - right.k);
  kept.push(made);
  return made;
}
let hits = 0;
for (let round = 0; round < 3; round++) {
  const readings: Reading[] = [];
  for (let at = 0; at < 5 + round; at++) readings.push({ k: (at * 7) % 5, name: `r${at}`, tags: [`t${at}`] });
  hits += sorted(readings)[3].k;
  const last = sorted(readings)[4];
  hits += last.k + last.name.length;
  console.log(last.name, last.tags.length, hits, kept.length);
}
