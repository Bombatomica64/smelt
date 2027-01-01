// Module tables that are only asked for a key are a `match` in the generated Rust.
const PRECEDENCE: Record<string, number> = { "||": 1, "&&": 2, "+": 10, "": 0.1, "é*/": -0, "\u{1F600}": NaN };
const STATUS = new Map<number, string>([[200, "OK"], [404, "Not Found"], [-1, "minus"], [0, "zero"], [200, "Fine"]]);
const KEYWORDS = new Set<string>(["if", "else", "if"]);
const CODES = new Set([1, 2, 3]);
const FLAGS: Record<string, boolean> = { on: true, off: false };
const PLAIN = { a: 1, b: 2 };
const NAMES: Record<"one" | "two", string> = { one: "uno", two: "due" };
const NUMERALS: Record<number, string> = { 1: "I", 5: "V" };
// These keep their container.
const COUNTED: Record<string, number> = { a: 1 };
const LISTED: Record<string, number> = { z: 1, a: 2 };
const ALIASED: Record<string, number> = { a: 1 };
const LOUD: Record<string, number> = { a: loud() };
const HALVES = new Map<number, string>([[0.5, "half"], [1, "one"]]);

function loud(): number { console.log("evaluated"); return 7; }

function status(code: number): string {
  const found = STATUS.get(code);
  if (found === undefined) return "none";
  return found + found.length;
}

class Scanner {
  seen = 0;
  take(word: string): string {
    if (KEYWORDS.has(word)) this.seen++;
    return `${word}:${PRECEDENCE[word] ?? "-"}:${FLAGS[word]}:${word in PLAIN}`;
  }
}

const scanner = new Scanner();
for (const word of ["||", "+", "", "é*/", "\u{1F600}", "if", "on", "off", "a", "nope", "\uD83D"]) console.log(scanner.take(word));
console.log(scanner.seen, Object.is(PRECEDENCE["é*/"], -0));
for (const code of [200, 404, -1, 0, -0, NaN, Infinity, 200.5, 1e300, 9007199254740993]) console.log(status(code), STATUS.has(code));
function known(code: number): boolean { return CODES.has(code); }
console.log([0, 1, 2, 2.5, 3].map((code) => known(code)));
function pick(name: "one" | "two"): string { return NAMES[name]; }
function numeral(n: number): string { return NUMERALS[n] ?? "no numeral"; }
console.log(pick("one"), pick("two"), numeral(5), numeral(2));
const closures = ["a", "b"].map((key) => () => PLAIN[key as "a" | "b"]);
console.log(closures.map((read) => read()));

COUNTED["b"] = (COUNTED["a"] ?? 0) + 1;
console.log(COUNTED["b"], COUNTED["a"]);
for (const key in LISTED) console.log(key, LISTED[key]);
const other: any = ALIASED;
other["a"] = 5;
console.log(ALIASED["a"], LOUD["a"], HALVES.get(0.5), HALVES.get(1));
// A counter of a loop, which can be a whole number in the program, is a key too.
function counted(): string {
  let text = "";
  for (let i = 0; i < 7; i++) { text += `${NUMERALS[i] ?? "-"}${CODES.has(i) ? "+" : "."}${STATUS.get(i * 100) ?? ""} `; }
  return text;
}
console.log(counted());
