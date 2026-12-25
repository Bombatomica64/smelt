// Calls whose first text cannot hold a `%`, though some of it is known only when the program runs. No
// format is looked for.

const argument = process.argv[2] ?? "%s and %d";

// literals, numbers and booleans as text, and what is made of them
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

// an absent text, which is printed as its word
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

// a union of texts, though the value arrives when the program runs
type Mode = "fast" | "slow";
const modes: Record<string, Mode> = { "%s and %d": "fast" };
export function report(mode: Mode): void {
  console.log(mode, 1);
}
report(modes[argument] ?? "slow");

// through a variable, a closure and a function
let state = "idle";
const rename = (): void => {
  state = `${state}!`;
};
function wrap(text: string): string {
  return `<${text}>`;
}
for (let i = 0; i < argument.length; i += 4) {
  rename();
  console.log(wrap(state), i);
}
