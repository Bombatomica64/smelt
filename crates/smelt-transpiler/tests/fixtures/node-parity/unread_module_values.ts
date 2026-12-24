// Module-level values nothing reads, between statements whose effects and
// errors must stay, each once and in source order.
const log: string[] = [];

function note(name: string): string {
  log.push(name);
  console.log(`note ${name}`);
  return name;
}

// Read by functions only.
const LIMIT = 10;
const HALF = LIMIT / 2;
const NAMES = ["Sun", "Mon"];
const ESCAPES: Record<string, string> = { "&": "&amp;", "<": "&lt;" };
const DIGITS = /^\d+$/;
const COUNTED = /o/g;
const MARK = Symbol("mark");

export function isMark(value: symbol): boolean {
  return value === MARK;
}
function describe(text: string): string {
  const day = NAMES[text.length % NAMES.length];
  const escaped = text.replace(/[&<]/g, (c) => ESCAPES[c] ?? c);
  return `${day} ${escaped} ${DIGITS.test(text)} ${text.length > HALF} ${text.replace(COUNTED, "0")}`;
}

// Read by nothing.
const unusedNumbers = [1, 2, 3];
const unusedNested = [unusedNumbers, [LIMIT]];
const unusedMap = new Map<string, number[]>([["a", unusedNumbers]]);
const unusedSet = new Set([...unusedNumbers, 4]);
const unusedText = `${LIMIT}-${HALF}`;
const unusedArrow = () => note("never");

// Read by nothing, with an effect in the initializer.
const first = note("first");
const list = [note("second"), note("third")];
const table = { a: note("fourth"), b: 1 };
class Counter {
  static made = 0;
  constructor() {
    Counter.made += 1;
    note(`counter ${Counter.made}`);
  }
}
const counter = new Counter();

// An initializer that throws.
let outcome = "none";
try {
  const zero = 0n;
  const quotient = 1n / zero;
  outcome = "divided";
} catch (error) {
  outcome = error instanceof RangeError ? "RangeError" : "other";
}
console.log(outcome);
try {
  const parsed = JSON.parse("{");
  outcome = "parsed";
} catch (error) {
  outcome = error instanceof SyntaxError ? "SyntaxError" : "other";
}
console.log(outcome);

// Read only through a capture, and written in a loop but never read.
const seen = [0];
[1, 2].forEach((n) => {
  seen.push(n);
});
const total = () => seen.reduce((sum, n) => sum + n, 0);
let last = [0];
for (const n of [1, 2]) {
  last = [n];
  note(`loop ${n}`);
}
// Statements whose own result nothing reads.
let stage = "loading";
function currentStage(): string {
  return stage;
}
stage = "loaded";
log.push("top");
log.length > 100 || log.unshift("start");

// One branch writes it from a call.
let chosen = "start";
if (log.length > 0) {
  chosen = note("chosen");
}

console.log(total(), currentStage());
console.log(describe("a<foo"), describe("42"), isMark(Symbol("mark")));
console.log(log.join(","));

// An operator that throws, whose result nothing reads.
function throwing(big: bigint, zero: bigint, which: number): string {
  try {
    if (which === 0) {
      const quotient = big / zero;
    } else if (which === 1) {
      const rest = big % zero;
    } else if (which === 2) {
      const power = big ** (zero - 1n);
    } else if (which === 3) {
      const mixed = (big as any) + 1;
    } else {
      const fine = big * zero;
    }
    return "nothing";
  } catch (error) {
    return error instanceof RangeError ? "RangeError" : "TypeError";
  }
}
console.log([0, 1, 2, 3, 4].map((which) => throwing(2n, 0n, which)).join(","));
