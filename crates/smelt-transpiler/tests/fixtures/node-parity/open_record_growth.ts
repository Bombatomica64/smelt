// A record literal a callee grows is an open record: its own struct, typed
// for the keys it declares, whose open shape holds the keys the callee adds,
// of any value type. A literal whose values share one type, grown only with
// values of that type, stays a dictionary, which holds them. `Object.assign` writes through the record itself; a
// generic callee returning `T & S` writes through the record's erased view.

function deepMerge<T extends Record<PropertyKey, any>, S extends Record<PropertyKey, any>>(
  target: T,
  source: S,
): T & S {
  const keys = Object.keys(source) as Array<keyof S>;
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i];
    const from = source[key];
    const into = target[key];
    if (typeof from === "object" && from !== null && typeof into === "object" && into !== null) {
      (target as any)[key] = deepMerge(into, from);
    } else {
      (target as any)[key] = from;
    }
  }
  return target as T & S;
}

function run(): void {
  // A literal whose values share one type, grown with values of others.
  const counts = { k: 1 };
  const grown = Object.assign(counts, { k: 2, label: "two" }, { list: [1, 2] });
  console.log(grown === counts, counts, Object.keys(counts), JSON.stringify(counts));
  console.log(counts.k + 1);

  // A literal of mixed values.
  const point = { x: 1, name: "p" };
  Object.assign(point, { y: 2 });
  console.log(point, Object.keys(point), point.x + 1, point.name.toUpperCase());

  // A key-set observation (`in`) keeps the dictionary, which still gains
  // every key.
  const bag = { n: 1, s: "s" };
  Object.assign(bag, { flag: true });
  console.log(bag, "flag" in bag, "missing" in bag);

  // A generic callee that writes keys into its target, nested objects too:
  // values of the target's one value type, then of another.
  const target = { a: 1, b: 2 };
  const result = deepMerge(target, { b: 3, c: 4 });
  console.log(result === target, target, Object.keys(target), target.a + target.b);
  const scores = { a: 1, b: 2 };
  const tagged = deepMerge(scores, { tag: "t", b: 5 });
  console.log(tagged === scores, scores, tagged.tag.toUpperCase(), scores.a + scores.b);
  // A declared key merged with a value of another type keeps the
  // dictionary: no field of the struct holds it.
  const slot = { a: null };
  const filled = deepMerge(slot, { a: [1, 2, 3] });
  console.log(filled, JSON.stringify(filled));
  const outer = { inner: { x: 1 }, n: 2 };
  deepMerge(outer, { inner: { y: 2 }, extra: "e" });
  console.log(outer, outer.inner, outer.inner.x + 1, JSON.stringify(outer));

  // A later write to a declared field is seen through the grown object.
  counts.k = 10;
  console.log(grown.k, JSON.stringify(grown));
}

run();
