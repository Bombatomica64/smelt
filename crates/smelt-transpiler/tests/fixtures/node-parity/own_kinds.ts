// Values of a literal union go through functions that are generic themselves.
type Mode = "fast" | "slow";
type Task = { mode: Mode; next: Mode[] };
type Same = <T>(value: T) => T;
type Tools = {
  same: Same;
  put: <T>(held: T[], item: T) => T[];
  first: <T>(held: T[]) => T | undefined;
};

const same: Same = (value) => value;
function each<T>(items: T[], change: <U>(item: U) => U): T[] {
  return items.map((item) => change(item));
}
const tools: Tools = {
  same: (value) => value,
  put: (held, item) => {
    held.push(item);
    return held;
  },
  first: (held) => held[0],
};

const task: Task = { mode: "fast", next: ["slow"] };
const kept: Mode = tools.same(task.mode);
const again = tools.same(task);
again.mode = "slow";
const more = tools.put(task.next, kept);
const head = tools.first(more);
const all = each(more, same);
let count = 0;
for (const mode of all) {
  switch (mode) {
    case "fast":
      count += 1;
      break;
    case "slow":
      count += 10;
      break;
  }
}
console.log(kept, task.mode, more === task.next, more, head === "slow", count);

const turn = <K, V>(key: K, value: V): Map<V, K> => new Map([[value, key]]);
const turned = turn<Mode, Mode>("fast", "slow");
console.log(turned.get("slow"), turned.get("slow") === kept, [...turned.keys()]);
export {};
