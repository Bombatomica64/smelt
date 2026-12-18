// An overload whose parameter is an open bound (`unknown`, an object of
// methods only) takes any value the bound admits. Each call reaches the
// implementation instantiated at its argument's own type, as a template is.

function shout(value: { toString(): string }, times: number): string;
function shout(value: string[], times: number): string;
function shout(value: { toString(): string }, times: number): string {
  return value.toString().toUpperCase().repeat(times);
}

function kind(value: unknown, loud: boolean): string;
function kind(value: unknown[], loud: boolean): string;
function kind(value: unknown, loud: boolean): string {
  const name = Array.isArray(value) ? "array" : typeof value;
  return loud ? name.toUpperCase() : name;
}

function twice(value: unknown, join: string): string;
function twice(value: unknown, join: string): string {
  return `${value}${join}${value}`;
}

console.log(shout(12, 2), shout("ab", 1), shout(true, 3), shout(["x", "y"], 2));
console.log(kind(1, false), kind("s", true), kind([1], false), kind(null, true), kind(2n, false));
console.log(twice(1.5, "-"), twice("ab", ""), twice(false, "/"), twice([1, 2], "|"));
