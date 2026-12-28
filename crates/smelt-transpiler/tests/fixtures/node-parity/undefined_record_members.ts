export {};
interface Step {
  done: boolean;
  next: unknown;
}
interface Next<T> {
  readonly done: boolean;
  readonly next: T;
}
interface End {
  readonly done: true;
  readonly stop: string;
}
class Held {
  value: unknown;
  label = "held";
}
function show(name: string, value: unknown): void {
  console.log(name, value, value === undefined, value === null, typeof value);
}
function lazy<T, U>(f: (value: T) => U): (value: T) => Next<U> | End {
  return (value) => ({ done: false, next: f(value) });
}
function run(values: readonly unknown[], step: (value: unknown) => Next<unknown> | End): unknown {
  const out: unknown[] = [];
  for (const value of values) {
    const result = step(value);
    if ("next" in result) out.push(result.next);
  }
  return out;
}
function item<T>(value: unknown): T {
  return (value as Next<T>).next;
}
const written: any = { done: false, next: undefined };
const step: Step = written;
show("written", step.next);
show("null", ({ done: false, next: null } as any as Step).next);
show("parsed", (JSON.parse('{"done":true}') as Step).next);
show("generic", item(written));
const asNext: Next<unknown> = written;
show("instance", asNext.next);
show("field", new Held().value);
const counts = run(
  [1, 2],
  lazy((value: unknown): number => (value === 1 ? 5 : (undefined as any))),
) as number[];
console.log(counts.length, counts[0]);
const steps = [written, { done: true, next: 1 }] as any as Step[];
for (const each of steps) show("listed", each.next);
