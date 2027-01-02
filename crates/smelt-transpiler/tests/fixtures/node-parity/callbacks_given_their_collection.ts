// A callback that is given the collection it is called for looks its own key up
// there: the type parameters of the collection are those of the argument.
function findValue<K, V>(map: Map<K, V>, test: (value: V, key: K, map: Map<K, V>) => boolean): V | undefined {
  for (const [key, value] of map) if (test(value, key, map)) return value;
  return undefined;
}
function findKey<K, V>(map: ReadonlyMap<K, V>, test: (key: K, map: ReadonlyMap<K, V>) => boolean): K | undefined {
  for (const key of map.keys()) if (test(key, map)) return key;
  return undefined;
}
function findIn<K, V>(maps: Map<K, V>[], test: (key: K, map: Map<K, V>) => boolean): V | undefined {
  for (const map of maps) for (const [key, value] of map) if (test(key, map)) return value;
  return undefined;
}
function findEntry<K, V>(entries: Iterable<[K, V]>, test: (key: K, map: Map<K, V>) => boolean): V | undefined {
  return findIn([new Map(entries)], test);
}
function look<K extends object, V>(map: WeakMap<K, V>, key: K, test: (key: K, map: WeakMap<K, V>) => boolean): V | undefined {
  return test(key, map) ? map.get(key) : undefined;
}
function countItems<T>(set: Set<T>, test: (item: T, set: Set<T>) => boolean): number {
  let count = 0;
  for (const item of set) if (test(item, set)) count += 1;
  return count;
}
function eachEntry<K, V>(map: Map<K, V>, visit: (value: V, key: K, map: Map<K, V>) => void): void {
  for (const [key, value] of [...map]) visit(value, key, map);
}
function pick<T>(items: T[], test: (item: T, at: number, items: T[]) => boolean): T | undefined {
  for (let at = 0; at < items.length; at++) if (test(items[at], at, items)) return items[at];
  return undefined;
}

const ages = new Map([["ann", { age: 36, active: true }], ["bob", { age: 40, active: false }]]);
console.log(findValue(ages, (_, key, all) => all.get(key)?.active === false));
console.log(findValue(ages, (_, key, all) => key === "ann" && all.get(key)?.active === false));
console.log(findValue(ages, (value, key, all) => all.get(key) === value) === ages.get("ann"));
console.log(findValue(ages, (value, key, all) => all.has(key) && value.age > 36)?.age);

const counts = new Map([["a", 1], ["b", 2]]);
console.log(findValue(counts, (value, key, all) => all.get(key) === 2 && value === 2));

const rows = new Map([[1, ["x", "y"]], [2, ["z"]]]);
console.log(findValue(rows, (_, key, all) => all.get(key)?.length === 1));

console.log(findKey(ages, (key, all) => all.get(key)?.age === 40));
console.log(findIn([new Map(), ages], (key, all) => all.get(key)?.age === 40) === ages.get("bob"));
console.log(findEntry(ages, (key, all) => all.get(key)?.age === 36), findEntry(ages.entries(), (key, all) => all.get(key)?.age === 40));
const owner = { name: "ann" };
console.log(look(new WeakMap([[owner, { text: "hi" }]]), owner, (key, all) => all.has(key) && all.get(key)?.text === "hi"));

eachEntry(ages, (value, key, all) => {
  all.set(key, { age: value.age + 1, active: value.active });
  all.set(`${key}!`, value);
});
console.log(ages);

const words = new Set(["ab", "b", "cab"]);
console.log(countItems(words, (word, all) => all.has(word.slice(1))));
const points = new Set([{ x: 1 }, { x: 2 }]);
console.log(countItems(points, (point, all) => all.has(point) && !all.has({ x: point.x })));

const people = [{ name: "ann", boss: 1 }, { name: "bob", boss: 1 }];
console.log(pick(people, (one, at, all) => all[one.boss] === one && at === 1)?.name);
console.log(pick(["p", "q"], (text, at, all) => all[1 - at] === "p" && text === "q"));
