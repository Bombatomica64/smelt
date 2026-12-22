// A function is a Map key and a Set member by its identity, also when its own
// type differs from the collection's (a closure that can throw, stored at a
// key type that cannot): set, get, has and delete all find it.
type F = (a: number) => number;
const k: F = (a) => {
  if (a < 0) throw new Error("neg");
  return a;
};
const plain: F = (a) => a + 1;
const m = new Map<F, string>();
m.set(k, "k");
m.set(plain, "plain");
console.log(m.size, m.get(k), m.has(k), m.get(plain), m.get((a) => a));
const s = new Set<F>([k]);
s.add(k);
console.log(s.size, s.has(k), s.has(plain));

// The stored adapter still calls the closure, and still throws.
for (const [f, name] of m) {
  try {
    console.log(name, f(-1));
  } catch (error) {
    console.log(name, (error as Error).message);
  }
}
console.log(m.delete(k), m.has(k), m.size, s.delete(k), s.size);

// Near miss: a key declared at another spelling of the same type.
const l: (n: number) => number = (n) => n * 2;
const byL = new Map<F, number>([[l, 1]]);
console.log(byL.has(l), byL.get(l), byL.has(plain));

// A key read back is the same key, and each closure made in a loop its own.
for (const f of [...m.keys()]) console.log(m.has(f), m.get(f));
const made: F[] = [];
for (let i = 0; i < 3; i++) made.push((a) => a + i);
const counts = new Map<F, number>();
for (const f of [...made, made[1], ...made]) counts.set(f, (counts.get(f) ?? 0) + 1);
console.log(counts.size, made.map((f) => counts.get(f)).join(), counts.delete(made[1]), counts.size);
