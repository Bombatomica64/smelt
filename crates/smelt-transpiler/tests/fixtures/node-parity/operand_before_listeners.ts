// An operand read before an abort or an event keeps its value: the listeners of a signal
// run before the call answers.
function pair(left: unknown, right: unknown): string {
  return `${String(left)} ${String(right)}`;
}
function both(left: number, right: number): string {
  return `${left} ${right}`;
}
function aborted(): string {
  let count = 1;
  const controller = new AbortController();
  controller.signal.addEventListener("abort", () => {
    count += 1;
  });
  const before = [count, controller.abort(), count];
  return before.map((it) => String(it)).join();
}
console.log("abort", aborted());

const heard: Event[] = [];
const teller = new AbortController();
teller.signal.addEventListener("abort", (event) => {
  heard.push(event);
});
teller.abort();
function dispatched(): string {
  let count = 1;
  const controller = new AbortController();
  controller.signal.addEventListener("abort", () => {
    count += 1;
  });
  const sent = pair(count, controller.signal.dispatchEvent(heard[0]));
  return `${sent} ${count}`;
}
console.log("dispatch", dispatched());

function emptied(): string {
  const xs = [1, 2, 3];
  const controller = new AbortController();
  controller.signal.addEventListener("abort", () => {
    xs.length = 0;
  });
  let sum = "";
  for (let i = 0; i < xs.length; i++) {
    if (i === 1) controller.abort();
    sum += `${xs[i]} `;
  }
  return sum;
}
console.log("a list emptied", emptied());

function spread(): string {
  const xs = [1, 2];
  const controller = new AbortController();
  controller.signal.addEventListener("abort", () => {
    xs.push(3);
  });
  const kept = [...xs];
  controller.abort();
  return both(kept.length, xs.length);
}
console.log("spread before", spread());
export {};
