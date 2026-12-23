// A generic function with an optional callback observes a `null` its `T` holds.
function kinds<T>(items: T[], pred?: (item: T) => boolean): string {
  let out = '';
  for (const item of items) {
    if (pred === undefined || pred(item)) {
      out += item === undefined ? 'u' : item === null ? 'n' : 'v';
    }
  }
  return out;
}
function firstOf<T>(items: T[], pred?: (item: T) => boolean): T | undefined {
  for (const item of items) {
    if (pred === undefined || pred(item)) {
      return item;
    }
  }
  return undefined;
}
function lastOf<T>(items: T[], pred?: (item: T) => boolean): T | null {
  let found: T | null = null;
  for (const item of items) {
    if (pred === undefined || pred(item)) {
      found = item;
    }
  }
  return found;
}
function main(): void {
  const items: (number | null)[] = [null, 1];
  const maybe: (number | undefined)[] = [undefined, 1];
  console.log(kinds(items), kinds(maybe), kinds(items, (item) => item === null));
  const a = firstOf(items);
  console.log(a, a === null, a === undefined, firstOf(items, (item) => item === 2));
  const b = lastOf(maybe, (item) => item === undefined);
  console.log(b, b === null, b === undefined, lastOf(maybe, (item) => item === 2));
}
main();
