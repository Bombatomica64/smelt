// A field or a tuple item that is read for the last time while the rest of its
// value lives on: in a loop, beside a closure, and in records of every storage.

type Line = { name: string; tags: string[]; note?: string };

// A pair and a record of the function's own.
function cut(text: string): [string, string] {
  return [text.slice(0, -1), text.slice(-1)];
}
function lineOf(text: string): Line {
  return { name: text, tags: text.split("") };
}

// Each turn has a pair of its own.
function turns(lines: [string, string[]][]): string {
  let out = "";
  for (const [name, tags] of lines) {
    const all = tags;
    all.push(name);
    out += name + all.join("") + ";";
  }
  return out;
}

// The pair outlives the turn: the next one reads the item again.
function sameEachTurn(text: string): string {
  const pair = cut(text);
  let out = "";
  for (let i = 0; i < 3; i++) {
    const first = pair[0];
    out += first + i;
  }
  return out + pair[1];
}

// Each turn puts back what it took.
function putBack(start: string): string {
  let pair = cut(start);
  let count = 0;
  for (let i = 0; i < 3; i++) {
    const text = pair[0];
    count += text.length;
    pair = [text + i, pair[1]];
  }
  return pair[0] + pair[1] + count;
}

// Taken on one way, read on the other after it.
function either(text: string, first: boolean): string[] {
  const line = lineOf(text);
  if (first) {
    const tags = line.tags;
    tags.push("taken");
    return tags;
  }
  return [line.name, ...line.tags];
}

// Leaves the loop with the item, or goes round and reads it again.
function until(text: string, stop: number): string {
  const pair = cut(text);
  let seen = 0;
  while (true) {
    if (seen === stop) {
      const kept = pair[0];
      return kept + seen;
    }
    seen += pair[0].length;
    if (seen > 10) return pair[1];
  }
}

// A handler reads what the body took.
function handled(text: string): string {
  const pair = cut(text);
  try {
    const first = pair[0];
    if (first === "bad") throw new Error(first + "!");
    return first;
  } catch (error) {
    return pair[0] + pair[1] + (error as Error).message;
  } finally {
    console.log("done", pair[1]);
  }
}

// A closure reads the record whenever it runs.
function captured(): string {
  const pair = cut("ab");
  const read = () => pair[0] + pair[1];
  const first = pair[0];
  return first + read() + read();
}

// It took its own of the item, and the rest stays.
function capturedPart(text: string): () => string {
  const line = lineOf(text);
  const name = line.name;
  const again = () => name + "?";
  console.log(line.tags);
  return again;
}

// A parameter of a callback, and one that is called more than once.
function callbacks(entries: [string, number][]): string[] {
  const label = (entry: [string, number]): string => {
    const name = entry[0];
    return name + entry[1];
  };
  return entries.map(label).concat(entries.map(([name]) => name)).concat(entries.map(label));
}

// A record nothing shares is held in the variable itself.
type Card = { title: string; words: string[]; note?: string };
function card(text: string): Card {
  return { title: text, words: text.split(""), note: text.length > 1 ? text + "." : undefined };
}
function dealt(texts: string[]): string {
  let out = "";
  for (const text of texts) {
    const one = card(text);
    const words = one.words;
    out += one.title + words.length;
    const note = one.note ?? "none";
    out += note + words.join("-") + ";";
  }
  return out;
}
function dealtAgain(text: string): string {
  const one = card(text);
  let out = "";
  for (let i = 0; i < 2; i++) {
    const title = one.title;
    out += title + i;
  }
  return out + one.words.join("+");
}
function cardOrNote(text: string, whole: boolean): string {
  const one = card(text);
  const title = one.title;
  if (whole) return title + JSON.stringify(one);
  return title + (one.note ?? "");
}
function capturedCard(text: string): string {
  const one = card(text);
  const show = () => one.title + one.words.length;
  const title = one.title;
  return title + show() + show();
}

// Two names of one object: taking a field through one leaves it in the other.
function shared(): string {
  const line: Line = { name: "n", tags: ["t"] };
  const other = line;
  const tags = line.tags;
  tags.push("u");
  other.name = "m";
  return other.tags.join("") + line.name;
}

// An object that points back at itself has a destructor in Rust.
class Knot {
  next: Knot | null = null;
  constructor(public label: string, public parts: string[]) {}
}
function knotted(): string {
  const knot = new Knot("k", ["p"]);
  knot.next = knot;
  const parts = knot.parts;
  parts.push("q");
  const label = knot.label;
  return label + parts.join("") + (knot.next === knot);
}

// The method has the whole record.
class Pair {
  constructor(private readonly left: string, private readonly right: string) {}
  both(): string {
    const left = this.left;
    return left + this.right + left;
  }
  static of(text: string): Pair {
    return new Pair(text, text + "'");
  }
}

// A function in a record, called where it is: it changes the variable it came from.
type Step = { run: (n: number) => number; seen: number };
let step: Step = { run: (n) => n + 1, seen: 0 };
step.run = (n) => {
  step = { run: (m) => m * 2, seen: step.seen + 1 };
  return n + 10;
};
console.log(step.run(1), step.run(5), step.seen);

// It gets a field of its own record to write into.
const grow: { add: (xs: number[], n: number) => number; xs: number[] } = {
  add: (xs, n) => xs.push(n),
  xs: [1],
};
console.log(grow.add(grow.xs, 2), grow.add(grow.xs, 3), grow.xs);

// Parts of parts, a part that is not there, and one read twice in a statement.
const deep: { pair: [string, string[]]; more: { a: string; b: string } } = {
  pair: ["x", ["y"]],
  more: { a: "1", b: "2" },
};
const [head, tail] = deep.pair;
const { a, b = "none" } = deep.more;
console.log(head, tail, a, b, deep.more.a + deep.more.a);
const maybe: Line = { name: "only", tags: [] };
const { note = "no note", name: only } = maybe;
console.log(note, only);

console.log(turns([["a", ["1"]], ["b", ["2", "3"]]]));
console.log(sameEachTurn("pq"));
console.log(putBack("tu"));
console.log(either("ef", true), either("ef", false));
console.log(until("abz", 4), until("abcz", 4));
console.log(handled("okz"), handled("badz"));
console.log(captured(), capturedPart("cd")());
console.log(callbacks([["m", 1], ["n", 2]]));
console.log(dealt(["ab", "c"]), dealtAgain("xy"));
console.log(cardOrNote("gh", true), cardOrNote("gh", false), capturedCard("jk"));
console.log(shared(), knotted(), Pair.of("v").both());
