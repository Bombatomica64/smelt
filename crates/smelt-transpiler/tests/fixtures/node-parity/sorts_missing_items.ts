// A sort puts each `undefined` last and asks no comparator about it, by
// whatever way a type parameter came to hold one.
type Order<T> = (left: T, right: T) => number;

let asked = 0;
function numbers(left: number | undefined, right: number | undefined): number {
  asked += 1;
  if (left === undefined || right === undefined) throw new Error("asked about undefined");
  return left - right;
}

function onlyPresent<T>(items: T[], order: Order<T>): T[] {
  items.sort(order);
  return items;
}

function direct<T>(items: T[], order: Order<T>): T[] {
  items.sort(order);
  return items;
}

function handsOn<T>(items: T[], order: Order<T>): T[] {
  return inner(items, order);
}

function inner<T>(items: T[], order: Order<T>): T[] {
  return items.sort(order);
}

function byKey<R, K extends keyof R>(rows: R[], key: K, order: Order<R[K]>): R[K][] {
  return direct(
    rows.map((row) => row[key]),
    order,
  );
}

function apply(run: (items: (number | undefined)[], order: Order<number | undefined>) => (number | undefined)[]): void {
  console.log(run([undefined, 3, 2], numbers));
}

function main(): void {
  console.log(onlyPresent([[3], [1], [2]], (left, right) => left[0] - right[0]));
  console.log(direct([3, undefined, 1, undefined, 2], numbers));
  console.log(handsOn([undefined, 9, 4], numbers));
  const rows: { n: number | undefined }[] = [{ n: undefined }, { n: 6 }, { n: 5 }];
  console.log(byKey(rows, "n", numbers));
  const nulls = direct<number | null | undefined>([undefined, null, 2, 1], (left, right) => (left ?? 0) - (right ?? 0));
  apply(direct);
  apply(handsOn);
  const chosen = asked > 0 ? direct : inner;
  console.log(chosen([undefined, 12, 11], numbers));
  const table = { sort: handsOn };
  console.log(table.sort([undefined, 14, 13], numbers));
  const any: any = direct;
  console.log(any([undefined, 16, 15], numbers));
  console.log(nulls, asked > 0);
}

main();
