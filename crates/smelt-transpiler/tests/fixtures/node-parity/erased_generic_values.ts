// A generic function is one function, whatever instance of it is read. Untyped
// code that holds it may call it with any value.
const present = <T>(value: T | null | undefined): T => value!;
const call = (run: (value: any) => unknown, value: unknown): unknown => run(value);

const numbers: (value?: number | null) => number = present;
const words: (value?: string | null) => string = present;
const untypedNumbers: any = numbers;
const untypedWords: any = words;
console.log(untypedNumbers === untypedWords, numbers(1) + 1, words("a") + "b");
console.log(untypedNumbers("text"), untypedWords(7), untypedWords([1, 2]));

const rows = [[1, 2], [3]];
console.log(call(present, rows) === rows, call(present<readonly number[]>, 5));

// The steps of a pipeline are values of one generic function at two types.
function pipe<A, B, C>(input: A, first: (value: A) => B, second: (value: B) => C): C;
function pipe(input: unknown, ...steps: readonly ((value: any) => unknown)[]): unknown {
  return steps.reduce((held, step) => step(held), input);
}
const head = <T>(items: readonly T[]): T | undefined => items[0];
console.log(pipe(rows, present, head) === rows[0], pipe("word", present, (text) => text.length));
console.log(pipe(3, present, present), pipe(rows, head, present));

// Read inside a function that is itself inside another one.
const held = (): ((value: unknown) => any) => {
  const inner = () => {
    const strings: (value?: string | null) => string = present;
    return strings as any;
  };
  return inner();
};
console.log(held()(12), held() === untypedNumbers);

// A list of functions that take any arguments, and one read where another is missing.
const chain = (...steps: ((...args: any[]) => any)[]) => (value: any) =>
  steps.reduce((result, step) => step(result), value);
function listed(): void {
  const counts: (value?: number | null) => number = present;
  const names: (value?: string | null) => string = present;
  console.log(chain(present<number>, present<string>)([7]), chain(counts, names)("last"));
  const given: ((...args: any[]) => any)[] = [];
  const first: (...args: any[]) => any = given[0] ?? names;
  const second: (...args: any[]) => any = given[1] ?? counts;
  console.log(first(8), second("kept"), first === second);
}
listed();

// The same for a function that answers a promise, and for generators.
const later = async <T>(value: T): Promise<T> => value;
const plain = async (value: number): Promise<number> => value + 1;
function* each<T>(items: readonly T[]): Generator<T> { yield* items; }
async function waited(): Promise<void> {
  const number: (value: number) => Promise<number> = later;
  const untyped: any = number;
  const untypedPlain: any = plain;
  const numbered: (items: readonly number[]) => Generator<number> = each;
  const untypedEach: any = numbered;
  console.log(await untyped("text"), await number(1), await untypedPlain(1), [...untypedEach(["a", 2])]);
}
void waited();
