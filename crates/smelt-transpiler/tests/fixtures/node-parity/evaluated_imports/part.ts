export function partition<T, S extends T>(data: readonly T[], predicate: (value: T, index: number) => value is S): [S[], Exclude<T, S>[]];
export function partition<T>(data: readonly T[], predicate: (value: T, index: number) => boolean): [T[], T[]];
export function partition<T>(data: readonly T[], predicate: (value: T, index: number) => boolean): [T[], T[]] {
  const left: T[] = [];
  const right: T[] = [];
  let index = 0;
  for (const item of data) {
    if (predicate(item, index)) left.push(item); else right.push(item);
    index += 1;
  }
  return [left, right];
}
