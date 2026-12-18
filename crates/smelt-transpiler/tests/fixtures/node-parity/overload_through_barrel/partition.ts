export function partition<T, U extends T>(
  arr: readonly T[],
  isInTruthy: (value: T, index: number, array: readonly T[]) => value is U,
): [truthy: U[], falsy: Array<Exclude<T, U>>];
export function partition<T>(
  arr: readonly T[],
  isInTruthy: (value: T, index: number, array: readonly T[]) => boolean,
): [truthy: T[], falsy: T[]];
export function partition<T>(
  arr: readonly T[],
  isInTruthy: (value: T, index: number, array: readonly T[]) => boolean,
): [truthy: T[], falsy: T[]] {
  const truthy: T[] = [];
  const falsy: T[] = [];
  for (let i = 0; i < arr.length; i++) {
    const value = arr[i];
    if (isInTruthy(value, i, arr)) truthy.push(value);
    else falsy.push(value);
  }
  return [truthy, falsy];
}
