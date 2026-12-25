// The keys of a record whose optional property a literal computes.
export {};
interface Opt { a: number; x?: number; run?(): string; }
const some: Opt = { a: 1, get x() { return this.a * 2; }, run() { return `run ${this.a}`; } };
const none: Opt = { a: 5 };
const given: Opt = { a: 7, x: undefined };
const show = (o: Opt): string => `${o.x} ${o.run?.()} ${Object.keys(o).join()} ${"x" in o} ${JSON.stringify(o)}`;
console.log(show(some), "|", show(none), "|", show(given));
some.a = 9;
console.log(some.x, some.run?.());
const merged: Opt = { ...some, a: 100 };
some.a = 10;
console.log(merged.x, merged.a, some.x);
interface Made { readonly make: () => number; n: number; }
const direct: Made = { n: 1, make: () => 5 };
const computed: Made = { n: 1, get make() { this.n += 1; const kept = this.n; return () => kept; } };
console.log(direct.make(), computed.make(), computed.make(), computed.n);
interface Tick { n: number; readonly next: number; }
const tick: Tick = { n: 0, get next() { this.n += 1; return this.n; } };
const read = (t: Tick | null): number | undefined => t?.next;
console.log(read(tick), read(null), JSON.stringify(tick), tick.n);
const held: { t: Tick } = { t: tick };
console.log(held.t.next, tick.next + tick.next, Object.values(tick).join());
const picked = (({ next, n }: Tick) => `${next} ${n}`)(tick);
console.log(picked);
