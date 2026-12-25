// Whether the first text of a `console` call can hold a `%`. The calls marked `plain` print their
// arguments as they are; every other one looks for a format when the program runs.

const argument = process.argv[2] ?? "%s and %d";

// plain: literals, numbers and booleans as text, and what is made of them
const count = 7;
console.log(`${count}: ${count > 1}`, "x");
console.log("a" + count, 1);
console.log((255).toString(16), (1.5).toFixed(2), 1);
console.log(typeof argument, argument.length);
console.log(btoa(argument), 1);
console.log(new Date(0).toISOString(), 1);
console.log("ab".padStart(5, "-").toUpperCase().slice(1), 1);
console.log(["a", String(count)].join("-"), 1);
console.log("a b".replace(argument, "_"), 1);

// plain: an absent text, which is printed as its word
function labelOf(name?: string): string | undefined {
  return name;
}
function orNull(name: string | null): string | null {
  return name;
}
console.log(labelOf(), "x");
console.log(labelOf("ada"), "x");
console.log(orNull(null), "x");
console.log(orNull("eve"), "x");

// plain: a union of texts, though the value arrives when the program runs
type Mode = "fast" | "slow";
const modes: Record<string, Mode> = { "%s and %d": "fast" };
export function report(mode: Mode): void {
  console.log(mode, 1);
}
report(modes[argument] ?? "slow");

// a format that arrives through a variable, a closure, a function, a list, a field and a method
let state = "idle";
console.log(state, 1, 2);
state = argument;
console.log(state, 1, 2);

let shared = "none";
const assign = (text: string): void => {
  shared = text;
};
assign(argument);
console.log(shared, 1, 2);

function wrap(text: string): string {
  return `<${text}>`;
}
console.log(wrap(argument), 1, 2);

const texts = ["plain"];
texts.push(argument);
console.log(texts[1], 1, 2);
console.log(texts.join("|"), 1, 2);

const holder = { text: "plain" };
holder.text = argument;
console.log(holder.text, 1, 2);

class Message {
  constructor(private text: string) {}
  read(): string {
    return this.text;
  }
}
console.log(new Message(argument).read(), 1, 2);

// a `%` the program makes itself
console.log("10" + "%", "s", 1);
console.log("%".repeat(count - 6) + "s", 1);
console.log(["", "s"].join("%"), 1);
console.log("s".padStart(count - 5, "%"), 1);
console.log("-s".replace("-", argument.slice(0, 1)), 1);
console.log("\uff05s".normalize("NFKC"), 1);
console.log("\uff05s".normalize("NFC"), 1);
console.log(atob("JXM="), 1);
console.log(encodeURIComponent(" s"), 1);
console.log(String.fromCharCode(count + 30, 115), 1);
console.log(JSON.stringify([argument]), 1, 2);

// a `%` that a loop brings in late, and one that a slice brings together
let grown = "";
for (const piece of ["a", argument.slice(0, 1), "s"]) {
  console.log(grown, 1);
  grown += piece;
}
console.log(grown, 1);

// a thrown message
try {
  throw new Error(argument);
} catch (error) {
  if (error instanceof Error) console.log(error.message, 1, 2);
}

// the properties of a regular expression are texts, numbers and booleans
const pattern = new RegExp(argument, "g");
console.log(pattern.source, pattern.flags, pattern.lastIndex);
console.log(pattern.flags, pattern.global);
