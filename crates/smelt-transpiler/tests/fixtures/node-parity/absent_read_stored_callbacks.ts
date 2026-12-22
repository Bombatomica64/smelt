// A function stored or registered before the assignment it reads, and called
// after it: storing a function runs none of it. A function that only stores
// what it is handed (into an array, a variable) runs nothing either.
let level: number;
var limit = 0;
const listeners: Array<() => void> = [];
let last: (() => number) | undefined = undefined;

function on(listener: () => void): void {
  listeners.push(listener);
}
function remember(reader: () => number): void {
  last = reader;
}
function report(): void {
  console.log(`level ${read()}`);
}
function read(): number {
  return level;
}
function checked(): number {
  return limit;
}

const handlers: Array<() => number> = [checked];
on(report);
on(() => {
  console.log(`twice ${read() * 2}`);
});
remember(read);
level = 3;
limit = 9;

for (const listener of listeners) {
  listener();
}
console.log(handlers[0]!());
console.log(last!());
