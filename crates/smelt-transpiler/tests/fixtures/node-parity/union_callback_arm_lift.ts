// A callback inside a union-arm parameter, with `T` inferred from `items`.
function countWhere<T>(items: readonly T[], test: ((item: T) => boolean) | T): number {
  let count = 0;
  for (const item of items) {
    if (typeof test === 'function') {
      if ((test as (item: T) => boolean)(item)) {
        count += 1;
      }
    } else if (item === test) {
      count += 1;
    }
  }
  return count;
}

function firstMatch<T>(items: readonly T[], test: ((item: T, index: number) => boolean) | [number]): T | undefined {
  for (let index = 0; index < items.length; index += 1) {
    const item = items[index];
    if (Array.isArray(test)) {
      if (index === test[0]) {
        return item;
      }
    } else if (test(item, index)) {
      return item;
    }
  }
  return undefined;
}

// A `T` arm may hold an array: `Array.isArray` and `typeof` ask its value.
function pickOne<T>(items: readonly T[], choice: T | [number]): string {
  if (Array.isArray(choice)) {
    return 'index ' + String(items[choice[0]]);
  }
  return 'item ' + typeof choice;
}

// Narrowing one union with a `T` arm to a smaller one keeps each arm.
function describeChoice<T>(items: readonly T[], choice: T | [number] | string): string {
  if (typeof choice === 'string') {
    return 'name ' + choice;
  }
  const rest = choice;
  if (Array.isArray(rest)) {
    return 'index ' + String(items[rest[0]]);
  }
  return 'item ' + typeof rest;
}

function viaAny(items: any, test: any): number {
  return countWhere(items, test);
}

console.log(countWhere([1, 2, 3, 4], (n) => n % 2 === 0));
console.log(countWhere([1, 2, 2, 4], 2));
console.log(countWhere(['a', 'bb', 'ccc'], (s) => s.length > 1));
console.log(firstMatch([10, 20, 30], (n, i) => n > 15 && i > 0));
console.log(firstMatch(['x', 'y', 'z'], [2]));
console.log(firstMatch(['x', 'y'], [5]));
const rows: number[][] = [[7], [8], [9]];
const row: number[] = rows[1];
console.log(pickOne(rows, row));
console.log(pickOne(['p', 'q'], [1]));
console.log(pickOne(['p', 'q'], 'q'));
console.log(describeChoice([true, false], [1]));
console.log(describeChoice([true, false], 'flag'));
console.log(describeChoice([true, false], false));
console.log(viaAny([1, 2, 3], 3));
console.log(viaAny([1, 2, 3], (n: number) => n > 1));
