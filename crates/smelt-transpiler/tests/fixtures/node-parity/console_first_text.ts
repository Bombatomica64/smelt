// Calls whose first text may be a format, which arrives in every way a text can.

const argument = process.argv[2] ?? "%s and %d";

const count = 7;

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

function raise(text: string): void {
  if (text !== "") throw text;
}

// a thrown text, and a local that only a closure writes
function caughtAndShared(text: string): void {
  try {
    throw text;
  } catch (caught) {
    console.log(caught, 1, 2);
  }
  try {
    raise(text);
  } catch (caught) {
    console.log(caught, 1, 2);
  }
  let local = "none";
  const write = (): void => {
    local = text;
  };
  write();
  console.log(local, 1, 2);
}
caughtAndShared(argument);

// the properties of a regular expression are texts, numbers and booleans
const pattern = new RegExp(argument, "g");
console.log(pattern.source, pattern.flags, pattern.lastIndex);
console.log(pattern.flags, pattern.global);
