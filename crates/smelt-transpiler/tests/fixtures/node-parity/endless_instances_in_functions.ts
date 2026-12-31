export {};
interface Nest<T> { value: T; next?: Nest<T[]> }
function wrap<T>(value: T): Nest<T> { return { value, next: { value: [value] } }; }
function depth<T>(nest: Nest<T>): number { return nest.next ? 1 + depth(nest.next) : 1; }
const nest = wrap("a");
const text: string = nest.value;
console.log(text.toUpperCase(), depth(nest), nest.next?.value.map((item) => item + "!").join());
interface Chain<T> { value: T; pair(): Chain<T[]> }
function chain<T>(value: T): Chain<T> { return { value, pair: () => chain([value, value]) }; }
const start = chain("x");
console.log(start.value.toUpperCase(), start.pair().value.join(), start.pair().pair().value.length);
// Declared in a function, beside another one of its name.
function first(): string {
  interface Local<T> { value: T; next?: Local<T[]> }
  const local: Local<string> = { value: "a", next: { value: ["b"] } };
  return local.value + (local.next?.value.length ?? 0);
}
function second(): number {
  interface Local<T> { value: T; other: number }
  const local: Local<number> = { value: 1, other: 2 };
  return local.value + local.other;
}
console.log(first(), second());
// What comes from outside is checked where the type is needed.
const parsed = JSON.parse('{"value":1,"next":{"value":5}}') as Nest<number>;
try {
  console.log(parsed.value + 1);
  const items: number[] = parsed.next!.value;
  console.log(items.map((n) => n + 1));
} catch (error) { console.log(error instanceof TypeError); }
