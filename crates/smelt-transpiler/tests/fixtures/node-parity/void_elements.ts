function pipe<A, B>(input: A, funcA: (input: A) => B): B;
function pipe<A, B, C>(input: A, funcA: (input: A) => B, funcB: (input: B) => C): C;
function pipe(input: unknown, ...functions: ReadonlyArray<(value: any) => unknown>): any {
  let output = input;
  for (const step of functions) output = step(output);
  return output;
}
function map<T, U>(by: (input: T) => U): (data: readonly T[]) => U[];
function map(...args: readonly unknown[]): unknown { return (data: any[]) => data.map(args[0] as any); }
interface Counter<F extends (...args: any[]) => any> { (...args: Parameters<F>): ReturnType<F>; calls: number; }
function counting<F extends (...args: any[]) => any>(by: any): Counter<F> {
  const counter: any = (value: any) => { counter.calls += 1; return by(value); };
  counter.calls = 0;
  return counter;
}
const counter = counting<(x: number) => void>((x: number) => x * 2);
const result = pipe([1, 2, 3], map((x: number) => x + 1), map(counter));
console.log(result, result.length, JSON.stringify(result) === JSON.stringify([4, 6, 8]));
