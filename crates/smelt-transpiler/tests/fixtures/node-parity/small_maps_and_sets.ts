// A `Map` or `Set` with few entries, and the sizes around the one where that ends.
type Point = { x: number };
const sizes = [0, 1, 7, 8, 9, 12, 13, 14, 30];
const prefix = 'a rather long common beginning of every key/'.repeat(3);
function check<K>(name: string, key: (index: number) => K): void {
  for (const size of sizes) {
    const keys = Array.from({ length: size }, (_, index) => key(index));
    const map = new Map<K, number>();
    const set = new Set<K>();
    keys.forEach((item, index) => { map.set(item, index); set.add(item); });
    keys.forEach((item, index) => { map.set(item, (map.get(item) ?? -1) + index); set.add(item); });
    const found = keys.filter((item) => map.has(item) && set.has(item)).length;
    const missed = map.has(key(size)) || set.has(key(size)) || map.delete(key(size)) || set.delete(key(size));
    const middle = keys[size >> 1];
    if (middle !== undefined) {
      console.log(map.delete(middle), map.delete(middle), set.delete(middle), set.delete(middle), map.get(middle) ?? 'gone');
      map.set(middle, 100);
      set.add(middle);
    }
    const last = keys[size - 1];
    if (last !== undefined) { map.delete(last); set.delete(last); }
    console.log(name, size, found, missed, map.size, set.size, [...map.values()].join(), [...set].map((item) => keys.findIndex((other) => Object.is(other, item))).join());
    for (const item of keys) { map.delete(item); set.delete(item); }
    console.log(map.size, set.size);
    keys.forEach((item, index) => map.set(item, index));
    console.log(map.size, new Map(map).size, new Set(keys).size);
  }
}
check('text', (index) => `k${index}`);
check('long', (index) => `${prefix}${index}`);
check('number', (index) => index * 1000 + 0.5);
check('sparse', (index) => index * 7919);
check('row', (index) => index);
check('bigint', (index) => BigInt(index) * 10n ** 20n);
check('bool', (index) => index % 2 === 0);
const points: Point[] = Array.from({ length: 31 }, (_, index) => ({ x: index }));
check('object', (index) => points[index]!);
const functions = Array.from({ length: 31 }, (_, index) => () => index);
check('function', (index) => functions[index]!);
check<unknown>('mixed', (index) => [index, String(index), null, undefined, NaN, true, points[index], functions[index]][index % 8]);

// NaN and the two zeros, in a small map and after it has grown.
for (const size of [2, 20]) {
  const map = new Map<number, string>([[NaN, 'nan'], [-0, 'zero']]);
  const set = new Set<number>([NaN, -0, 0, NaN]);
  for (let index = 2; index < size; index++) { map.set(index * 3.5, 'x'); set.add(index * 3.5); }
  console.log(map.get(NaN), map.get(0), map.get(-0), map.size, set.size, set.has(-0), set.has(NaN));
  console.log(map.delete(-0), map.has(0), map.delete(NaN), map.has(NaN));
}

// Writes while it is walked.
for (const size of [3, 8, 9, 20]) {
  const map = new Map<string, number>();
  for (let index = 0; index < size; index++) map.set(`w${index}`, index);
  const seen: string[] = [];
  for (const [key, value] of map) {
    seen.push(key);
    if (value % 2 === 0) map.delete(key);
    if (value === 1) { map.delete('w2'); map.set('w0', 50); map.set('late', 51); }
  }
  console.log(seen.join(), [...map.keys()].join(), map.size);
  const set = new Set(seen);
  const walked: string[] = [];
  set.forEach((item) => { walked.push(item); set.delete(item); if (walked.length < 5) set.add(`again${walked.length}`); });
  console.log(walked.join(), set.size);
  const iterator = map.keys();
  map.clear();
  map.set('after', 1);
  console.log([...iterator].join(), map.size);
}
// A name for the same map, and a copy of it.
const one = new Map([['a', 1]]);
const same = one;
const copy = new Map(one);
for (let index = 0; index < 10; index++) same.set(`n${index}`, index);
console.log(one.size, copy.size, one.get('n9'), copy.get('n9'), one.get('a'));
const empty = new Map<string, number>();
console.log(empty.get('x'), empty.has('x'), empty.delete('x'), [...empty].length);
