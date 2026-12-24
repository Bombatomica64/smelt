// The pattern of `split`, `replace` and `replaceAll` is used as the value it
// holds: a `RegExp`, a text, or an absent value.
type Pattern = RegExp | string;

const known: Record<string, Pattern> = { regexp: /[;,.]/gu, text: "." };
const only: Record<string, RegExp> = { regexp: /[;,]/u };
const line = "a,b;c.d";

function splits(key: string): string {
  const declared = known[key]!;
  const looked = known[key];
  return [line.split(declared), line.split(looked), line.split(looked, 2)].map((parts) => parts.join("|")).join(" ");
}

function replaces(key: string): string {
  const declared = known[key]!;
  const looked = known[key];
  return [line.replace(declared, "-"), line.replace(looked, "-"), line.replaceAll(declared, "-"), line.replaceAll(looked, "-")].join(" ");
}

for (const key of ["regexp", "text"]) {
  console.log(key, splits(key), replaces(key));
}

// The `RegExp` is not the first arm, and the text of one is read too.
function clean(text: string, by: string | number | RegExp): string {
  return text.split(String(by)).length + " " + text.replace(by as Pattern, "_") + " " + String(by);
}
console.log(clean("a1b1", "1"), clean("a1b1", /\d/g), clean("x/b/gy", /b/g));

// Only a `RegExp`.
function first(key: string): string {
  const by = only[key];
  return [line.split(by).join("|"), line.replace(by, "-")].join(" ");
}
console.log(first("regexp"));

// An absent separator leaves the text whole; an absent pattern is its word.
const words = "a undefined b";
console.log(words.split(only["none"]).join("|"), words.split(known["none"]).join("|"));
console.log(words.replace(known["none"], "-"), words.replace(only["none"], "-"));
const texts: Record<string, string> = { space: " " };
console.log("1 undefined 2".split(texts["none"]).length, "1 undefined 2".split(texts["space"]).length);

// An `any` holds either.
function erased(by: any): string {
  return "xnull1".split(by).join("|") + " " + "xnull1".replace(by, "-") + " " + "xnull1".replaceAll(by, "-");
}
console.log(erased(/[ul]/g), erased("l"), erased(null), erased(undefined), erased(1));
console.log("a[object Object]b".split({ source: "a" } as any).join("|"));

// Two tests leave a `RegExp` or a text.
function firstTwo(by: Pattern | number | null, text: string): string[] {
  if (by !== null && typeof by !== "number") return text.split(by, 2);
  return [text];
}
console.log(firstTwo(/[;,]/u, "a,b;c"), firstTwo(";", "a,b;c"), firstTwo(1, "a"), firstTwo(null, "a"));

// A global pattern matches every time it is used.
const shared: Pattern = /b/g;
function twice(by: Pattern): string {
  return "abab".replace(by, "-") + "abab".replace(by, "+") + "abab".split(by).length;
}
console.log(twice(shared), twice("b"));

// The receiver, the pattern and the replacement become text in that order, once
// each; nothing after a conversion that throws is converted.
const steps: string[] = [];
function named(name: string, text: string): any {
  return {
    toString() {
      steps.push(name);
      return text;
    },
  };
}
const refuses: any = {
  toString() {
    steps.push("refuses");
    throw new Error("no text");
  },
};
function inOrder(receiver: any, by: any, next: any): string {
  steps.length = 0;
  let answer: string;
  try {
    answer = String(receiver).replace(by, next) + " " + String(receiver).split(by).join("|");
  } catch (error) {
    answer = (error as Error).message;
  }
  return answer + " " + steps.join(",");
}
console.log(inOrder(named("receiver", "cat"), named("pattern", "a"), named("replacement", "o")));
console.log(inOrder(named("receiver", "cat"), /a/, named("replacement", "o")));
console.log(inOrder(named("receiver", "cat"), refuses, named("replacement", "o")));
