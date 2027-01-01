function first<T>(xs: readonly T[]): T {
  let best = undefined as T | undefined;
  for (const x of xs) {
    if (best === undefined) best = x;
  }
  return best as T;
}
function last<T>(xs: readonly T[]): T {
  let best: T | undefined;
  for (const x of xs) best = x;
  return best!;
}
function get<T>(held: Map<string, T>, key: string): T {
  return held.get(key) as T;
}
class Box<T> {
  value: T | undefined;
  get(): T {
    return this.value as T;
  }
}

console.log(first<number>([]), last<number>([]), get(new Map<string, number>(), "a"));
console.log(first([3, 4]), last([3, 4]), get(new Map([["a", 5]]), "a"));
const n = first<number>([]);
console.log(n === undefined, n + 1, `${n}`, Number.isNaN(n + 1));
const box = new Box<number>();
console.log(box.get());
box.value = 3;
console.log(box.get());
