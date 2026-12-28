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
