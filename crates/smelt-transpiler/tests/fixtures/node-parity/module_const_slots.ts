// Module-level constants the source builds ONCE: a `Set` and an array of
// literals, and `RegExp` literals. Every read is the same object, so a write
// through one function is seen by another and a `/g` pattern's `lastIndex`
// carries from call to call. A regex literal inside a function is a fresh
// object per evaluation; consumed directly by `test` without `g`/`y`, that
// freshness is unobservable.

const SEPARATORS = new Set(["-", "_", " "]);
const VOWELS = ["a", "e", "i", "o", "u"];
const COUNTER = /a/g;
const DIGITS = /\d+/g;
const WORDS = /[a-z]+/g;

function splitWords(text: string): string[] {
  const words: string[] = [];
  let word = "";
  for (const ch of text) {
    if (SEPARATORS.has(ch)) {
      if (word.length > 0) {
        words.push(word);
        word = "";
      }
      continue;
    }
    if (/[a-z]$/u.test(word) && /[A-Z]/u.test(ch)) {
      words.push(word);
      word = "";
    }
    word += ch;
  }
  if (word.length > 0) {
    words.push(word);
  }
  return words;
}

function addTo(list: string[], item: string): void {
  list.push(item);
}

function grow(): number {
  addTo(VOWELS, "y");
  return VOWELS.length;
}

function vowelCount(): number {
  return VOWELS.length;
}

function countA(text: string): boolean {
  return COUNTER.test(text);
}

function digitRuns(text: string): string[] {
  const runs: string[] = [];
  let found: RegExpExecArray | null = DIGITS.exec(text);
  while (found !== null) {
    runs.push(found[0]);
    found = DIGITS.exec(text);
  }
  return runs;
}

function freshEachTime(text: string): boolean {
  return /b/.test(text);
}

// `match` with a global constant answers the plain `string[]` of every
// match: its flags are the slot's object's flags.
function lastWordAt(text: string): number {
  const words = text.match(WORDS)!;
  return text.indexOf(words[words.length - 1]);
}

console.log(splitWords("helloWorld foo-bar_baz quxQuux").join(","));
console.log(splitWords("").length, splitWords("--").length);
console.log(grow(), vowelCount(), grow(), vowelCount());
console.log(countA("a"), countA("a"), countA("a"));
console.log(digitRuns("a1b22c333").join(","), digitRuns("x4").join(","));
console.log(freshEachTime("abc"), freshEachTime("xyz"), freshEachTime("b"));
console.log(lastWordAt("12 ab cd"), lastWordAt("xyz"));
