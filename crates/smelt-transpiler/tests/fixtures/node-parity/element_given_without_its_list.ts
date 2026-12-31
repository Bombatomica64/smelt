// An element is given without its list, so the list has no missing one after it.
function same(a: any, b: any): boolean { return a === b || (a !== a && b !== b); }
function firstText<T>(items: T[]): number { for (let i = 0; i < items.length; i++) if (typeof items[i] === "string") return i; return -1; }
function indexOf<T>(items: T[], value: T): number {
  const index = firstText(items);
  if (index >= 0 && same(items[index], value)) return index;
  return same(items[9], undefined) ? -1 : -2;
}
console.log(indexOf([1, 2], 2), indexOf(["a", "b"], "a"), indexOf(["b"], "a"), indexOf([""], ""));
// A row is one the function can fill.
function add<U>(row: U[], item: U): void { row.push(item); }
function addTo<T>(rows: T[][], items: T[]): string { add(rows[0]!, items[9]!); const last = rows[0]![1]; return last === undefined ? "absent" : typeof last; }
console.log(addTo([[1]], [2]), addTo([["a"]], ["b"]));
