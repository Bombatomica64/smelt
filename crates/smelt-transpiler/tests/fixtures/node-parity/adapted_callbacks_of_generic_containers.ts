// A generic function that takes a container of callbacks, adds to it, and answers one.
function register<T>(handlers: ((value: T) => void)[], extra: (value: T) => void): number {
  handlers.push(extra);
  return handlers.length;
}
function emit<T>(handlers: ((value: T) => void)[], value: T): void {
  for (const handler of handlers) handler(value);
}
function table<T>(first: (value: T) => string): Record<string, (value: T) => string> {
  return { first, again: (value) => first(value) + first(value) };
}
function maybe<T>(on: boolean, value: T): ((next: T) => T[]) | undefined {
  return on ? (next) => [value, next] : undefined;
}
const seen: string[] = [];
const numbers: ((value: number) => void)[] = [(n) => seen.push(`a${n + 1}`)];
console.log(register(numbers, (n) => seen.push(`b${n * 2}`)), numbers.length);
emit(numbers, 4);
for (const handler of numbers) handler(5);
const words: ((value: string) => void)[] = [];
register(words, (w) => seen.push(w.toUpperCase()));
emit(words, "x");
console.log(seen.join(","));
const shown = table<number>((n) => n.toFixed(1));
console.log(shown.first(2), shown.again(3));
const pair = maybe(true, "p");
console.log(pair ? pair("q").join("-") : "none", maybe(false, 1) === undefined);
