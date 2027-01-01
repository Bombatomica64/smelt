// A type parameter that is only in a list, a map, a set or a function.
function cell<A>(a: A) {
  return { items: [a], get: () => a, by: new Map([["k", a]]) };
}
const n = cell(1);
const s = cell("s");
n.items.push(2);
n.by.set("j", 7);
console.log(
  n.items.join(),
  n.get() + 1,
  n.by.get("j"),
  n.by.size,
  s.items,
  s.get().length,
  s.by.get("k"),
);
function setter<A>(start: A) {
  const box = {
    value: start,
    set: (next: A) => {
      box.value = next;
    },
  };
  return box;
}
const b = setter("a");
const same = b;
b.set("z");
console.log(same.value, b.value, same === b);
function maybe<A>(a: A, yes: boolean) {
  return { a: yes ? a : undefined, list: yes ? [a] : [] };
}
console.log(maybe(1, true), maybe(1, false), maybe("q", true).a?.length);
function grouped<T, K extends string>(items: T[], key: (item: T) => K) {
  const seen = new Set<K>();
  for (const i of items) seen.add(key(i));
  return { items, seen, size: seen.size };
}
console.log(grouped([1, 2, 3], (i) => (i % 2 ? "odd" : "even")));
export {};
