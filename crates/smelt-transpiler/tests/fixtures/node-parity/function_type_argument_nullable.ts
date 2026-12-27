type H = (() => string) | null;
interface Slot<T> { value: T; all: T[]; index: Record<string, T>; seen: Set<T> }
const f = () => "f";
const slot: Slot<() => string> = { value: f, all: [f], index: { f }, seen: new Set([f]) };
const idx: Record<string, () => string> = slot.index;
idx.g = () => "g";
console.log(Object.keys(slot.index), slot.index.g(), idx.f === slot.value);
const s: Set<() => string> = slot.seen;
s.add(idx.g);
console.log(slot.seen.size, slot.seen.has(idx.g), s.has(f), s.delete(f), slot.seen.size);
for (const h of slot.seen) console.log(h());
const h: Slot<H> = { value: null, all: [null, f], index: {}, seen: new Set() };
console.log(h.value === null, h.all[0] === null, h.all[1]?.(), h.all.map((x) => (x ? x() : "none")));
h.value = f;
h.all[0] = f;
console.log(h.value(), h.all[0] === h.all[1], h.all.length);
const nested: Slot<(() => string)[]> = { value: [f], all: [[f]], index: {}, seen: new Set() };
const inner = nested.all[0];
inner.push(() => "late");
console.log(nested.all[0].length, nested.all[0][1](), nested.value.map((x) => x()));
async function later(x: Slot<() => string>): Promise<string[]> { return Promise.all(x.all.map(async (g) => g())); }
later(slot).then((r) => console.log(r));
