// A closure inside a declaration's initializer names the binding declared: a
// module binding, a local, one of a block, and one a loop makes anew each time.
const own = { n: 1, get() { return own.n; } };
console.log(own.get());
own.n = 2;
console.log(own.get(), own.n);
const node: any = { id: 3, next: () => node };
console.log(node.next().id, node.next() === node);
let stopped: any = { stop() { stopped = null; } };
stopped.stop();
console.log(stopped);
let moved: { n: number; get: () => number } = { n: 1, get: () => moved.n };
moved = { n: 5, get: moved.get };
console.log(moved.get());

function inside(): string {
  let job: { id: number; cancel: () => void } | null = {
    id: 7,
    cancel: () => { job = null; },
  };
  const before = job.id;
  job.cancel();
  let count = { value: 0, up: () => { count = { ...count, value: count.value + 1 }; } };
  count.up();
  count.up();
  return `${before} ${job} ${count.value}`;
}
console.log(inside());

if (own.n > 0) {
  const inner = { n: 9, get: () => inner.n };
  console.log(inner.get());
}
const kept: (() => string)[] = [];
for (let i = 0; i < 3; i++) {
  let item: { id: number; drop: () => void } | null = { id: i, drop: () => { item = null; } };
  const drop = item.drop;
  if (i === 1) drop();
  kept.push(() => (item === null ? "gone" : `item ${item.id}`));
}
console.log(kept.map((f) => f()).join());

// A function in a `let` names the binding, not itself.
let depth = 0;
while (depth < 2) {
  let count: (n: number) => number = (n) => (n > 0 ? count(n - 1) : depth);
  console.log(count(2));
  depth++;
}
function replaced(): string {
  let arrow: (n: number) => number = (n) => (n > 0 ? arrow(n - 1) : 5);
  let written: (n: number) => number = function (n) { return n > 0 ? written(n - 1) : 5; };
  const first = arrow;
  const second = written;
  const before = `${first(3)} ${second(3)}`;
  arrow = () => 9;
  written = () => 8;
  return `${before} ${first(3)} ${first(0)} ${second(3)} ${second(0)}`;
}
console.log(replaced());

// Two that name each other, an instance, an async arrow, and one run too early.
class Store { size = 3; constructor(public read: () => number) {} }
const store = new Store(() => store.size);
store.size = 4;
function together(): string {
  const left = { n: 1, other: () => right.n };
  const right = { n: 2, other: () => left.n };
  let own = new Store(() => own.size + 1);
  own.size = 10;
  return `${left.other()} ${right.other()} ${own.read()}`;
}
console.log(store.read(), together());
function run<T>(f: () => T): T { return f(); }
function early(): number { const x: number = run(() => x); return x; }
try { early(); } catch (error) { console.log((error as Error).name, (error as Error).message); }
const again = async (n: number): Promise<string> => { await null; return n === 0 ? "done" : again(n - 1); };
again(2).then((text) => console.log(text));
