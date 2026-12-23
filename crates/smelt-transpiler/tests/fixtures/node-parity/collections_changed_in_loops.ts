// A loop over a Map or Set that changes it: what is visited, in what order.
const log: string[] = [];
function flush(label: string): void {
  console.log(label, log.join(" "));
  log.length = 0;
}
function filled(size: number): Map<string, number> {
  const map = new Map<string, number>();
  for (let i = 0; i < size; i++) map.set(`k${i}`, i);
  return map;
}

// Deleting the visited entry: small maps, and ones large enough to compact.
for (const size of [1, 3, 12, 13, 40, 200]) {
  const map = filled(size);
  let visited = 0;
  for (const [key] of map) {
    map.delete(key);
    visited++;
  }
  console.log("delete visited", size, visited, map.size);
}

// Deleting ahead, behind, and every other entry.
{
  const map = filled(30);
  for (const [key, value] of map) {
    log.push(key);
    if (value % 3 === 0) map.delete(`k${value + 1}`);
    if (value % 5 === 4) map.delete(`k${value - 2}`);
  }
  flush("ahead and behind");
  console.log([...map.keys()].join(" "));
}

// Deleted and added again: visited again, at the end.
{
  const map = filled(4);
  let turns = 0;
  for (const [key, value] of map) {
    log.push(`${key}=${value}`);
    if (turns++ < 6) {
      map.delete(key);
      map.set(key, value + 10);
    }
  }
  flush("re-added");
}
// Added while deleted entries have left holes behind.
for (const size of [13, 30]) {
  const map = filled(size);
  const set = new Set(map.keys());
  for (const [key, value] of map) {
    log.push(key);
    map.delete(`k${value + 1}`);
    if (value % 6 === 0 && value < 200) map.set(`m${value}`, value + 101);
  }
  flush(`added among holes ${size}`);
  for (const key of set) {
    log.push(key);
    set.delete("k4");
    if (key.length < 4) set.add(`${key}+`);
  }
  flush(`added among holes of a set ${size}`);
}
// A replaced value is not a new entry.
{
  const map = filled(3);
  for (const [key, value] of map) {
    map.set(key, value + 1);
    map.set("k2", 100);
    log.push(`${key}=${value}`);
  }
  flush("replaced");
}

// clear() during the loop, with and without entries added after it.
for (const size of [2, 50]) {
  const map = filled(size);
  let turns = 0;
  for (const [key] of map) {
    log.push(key);
    if (++turns === 2) map.clear();
  }
  map.set("after", 1);
  for (const key of map.keys()) log.push(key);
  flush(`cleared ${size}`);
  turns = 0;
  for (const key of map.keys()) {
    log.push(key);
    if (++turns < 5) {
      map.clear();
      map.set(`n${turns}`, turns);
    }
  }
  flush(`cleared and added ${size}`);
}

// Two loops at once on one map, the inner one deleting past the outer one.
{
  const map = filled(40);
  for (const [outer, value] of map) {
    log.push(`[${outer}`);
    for (const inner of map.keys()) {
      if (inner !== outer && Number(inner.slice(1)) % (value + 2) === 0) {
        map.delete(inner);
        log.push(inner);
      }
    }
    log.push("]");
  }
  flush("nested");
}

// A compaction while iterators are half-way, each at its own place.
{
  const map = filled(100);
  const early = map.keys();
  const late = map.entries();
  for (let i = 0; i < 5; i++) early.next();
  for (let i = 0; i < 90; i++) late.next();
  for (let i = 3; i < 95; i++) map.delete(`k${i}`);
  map.set("new", -1);
  log.push(String(early.next().value), String(late.next().value));
  for (const key of early) log.push(key);
  flush("early");
  for (const [key, value] of late) log.push(`${key}=${value}`);
  flush("late");
  map.set("unseen", 0);
  console.log(early.next().done, late.next().done);
}

// Sets of numbers, strings and objects.
{
  const numbers = new Set<number>([5, 6, 7]);
  for (const n of numbers) {
    log.push(String(n));
    numbers.delete(n);
    if (n < 20) numbers.add(n * 2);
  }
  flush("numbers");
  const words = new Set<string>(["a", "b", "c", "d"]);
  for (const word of words) {
    log.push(word);
    words.delete("c");
    words.add(word + word.length);
    if (words.size > 12) break;
  }
  flush("words");
  const items: { id: number }[] = [];
  for (let id = 0; id < 20; id++) items.push({ id });
  const objects = new Set(items);
  for (const item of objects) {
    log.push(String(item.id));
    objects.delete(items[(item.id * 7) % 20]);
  }
  flush("objects");
  for (const [a, b] of new Set([1, 2]).entries()) log.push(`${a}${b}`);
  flush("entries");
}

// forEach is live too, and a Set's passes the member twice.
{
  const map = filled(5);
  let turns = 0;
  map.forEach((value, key) => {
    log.push(`${key}=${value}`);
    map.delete(key);
    map.delete("k3");
    if (turns++ < 3) map.set(key, value + 100);
  });
  flush("Map.forEach");
  map.forEach((value) => {
    log.push(String(value));
    map.clear();
  });
  flush("Map.forEach value");
  const set = new Set<number>([1, 2, 3]);
  set.forEach((value, again) => {
    log.push(`${value}/${again}`);
    set.delete(value);
    if (value < 6) set.add(value + 3);
  });
  flush("Set.forEach");
  set.forEach((value) => {
    log.push(String(value));
  });
  flush("Set.forEach left");
}

// break, continue and a throw leave the map usable.
{
  const map = filled(20);
  outer: for (const key of map.keys()) {
    for (const value of map.values()) {
      if (value % 2 === 0) continue outer;
      map.delete(key);
      break;
    }
  }
  try {
    for (const [key, value] of map) {
      map.delete(key);
      if (value === 7) throw new Error("stop");
    }
  } catch (error) {
    log.push((error as Error).message);
  }
  log.push(...map.keys());
  flush("left");
}

// Order, lookups and spreads after many deletions.
{
  const map = new Map<number, string>();
  for (let i = 0; i < 500; i++) map.set(i, `v${i}`);
  for (let i = 0; i < 500; i++) if (i % 50 !== 0) map.delete(i);
  map.set(1, "again");
  map.set(450, "replaced");
  console.log(JSON.stringify([...map]), map.has(2), map.get(1), map.size);
}
// A record keeps its order too: what is copied is not changed by the loop.
{
  const record: Record<string, number> = {};
  for (let i = 0; i < 30; i++) record[`p${i}`] = i;
  for (const key of Object.keys(record)) if (record[key] % 4 !== 1) delete record[key];
  record["7"] = 7;
  record["p0"] = 0;
  record["3"] = 3;
  console.log(JSON.stringify(record));
}
