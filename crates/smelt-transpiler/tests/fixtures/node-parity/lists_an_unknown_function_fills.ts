// What a function given as a value may put in the lists it is called with.
type Keep<T, S extends T> = (value: T) => value is S;
type Fill<T> = (into: T[], from: T[], at: number) => T;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
const fill = <T,>(into: T[], from: T[], at: number): T => {
  into.push(from[at]);
  return from[0];
};

function filled<T, S extends T>(items: T[], at: number, put: Fill<T>, keep: Keep<T, S>): S | string {
  const found: T[] = [];
  put(found, items, at);
  for (const row of found) {
    if (row) return keep(row) ? row : "refused";
    return "none";
  }
  return "empty";
}
console.log("filled", filled(rows, 0, fill, two), filled(rows, 1, fill, two));

function told<T>(items: T[], at: number, put: Fill<T>): string {
  const found: T[] = [];
  put(found, items, at);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
console.log("told", told(rows, 0, fill), told(rows, 5, fill));

// An argument of no type says nothing of the function it is given to.
function folded<T>(next: (kept: T, note: unknown) => T, first: T): T {
  let kept = first;
  kept = next(kept, "again");
  return next(kept, null);
}
console.log("folded", folded((kept: string, note) => kept + String(note), "x"));
