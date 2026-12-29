// A dictionary answered by a function known only at run time is the object the
// function holds: each side reads what the other writes.

type Handler<F> = { on: F };

// Answered by the function: the caller writes the object the function keeps.
type Make = (key: string) => Record<string, number>;
const made: Record<string, number> = { zero: 0 };
function make(handler: Handler<Make>, key: string): Record<string, number> {
  const answer = handler.on(key);
  answer[key] = 1;
  return answer;
}
const answer = make({ on: () => made }, "k");
answer.more = 2;
made.back = 3;
console.log(JSON.stringify(made), JSON.stringify(answer), answer === made);

type Find = (key: string) => Record<string, string> | undefined;
const table: Record<string, string> = { a: "b" };
function find(handler: Handler<Find>, key: string): void {
  const found = handler.on(key);
  if (found) found[key] = "found";
}
const finder: Handler<Find> = { on: (key) => (key === "none" ? undefined : table) };
find(finder, "none");
find(finder, "c");
console.log(JSON.stringify(table));

// In a list, and in a record.
type All = () => Record<string, number>[];
function all(handler: Handler<All>): void {
  for (const each of handler.on()) each.all = 1;
}
type Pack = () => { counts: Record<string, number> };
function pack(handler: Handler<Pack>): void {
  handler.on().counts.packed = 1;
}
all({ on: () => [made] });
pack({ on: () => ({ counts: made }) });
console.log(JSON.stringify(made));

// Number keys.
type MakeNumbers = () => Record<number, number>;
const numbers: Record<number, number> = { 5: 0 };
function makeNumbers(handler: Handler<MakeNumbers>): Record<number, number> {
  return handler.on();
}
const gotNumbers = makeNumbers({ on: () => numbers });
gotNumbers[1] = 1;
numbers[2] = 2;
console.log(JSON.stringify(numbers), JSON.stringify(gotNumbers));
