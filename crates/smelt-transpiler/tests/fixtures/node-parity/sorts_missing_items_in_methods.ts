// A sort puts each `undefined` last and asks no comparator about it, whether a
// class method that a call reaches by its key sorts or hands the items on.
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

class Up {
  put<T>(items: T[], order: Order<T>): T[] {
    return handsOn(items, order);
  }
}

// Nothing below is called by name with an `undefined`: only a call through an
// untyped object gives one.
class Sorts {
  put<T>(items: T[], order: Order<T>): T[] {
    items.sort(order);
    return items;
  }
}

function onlyFromAMethod<T>(items: T[], order: Order<T>): T[] {
  return items.sort(order);
}

class HandsOn {
  put<T>(items: T[], order: Order<T>): T[] {
    return onlyFromAMethod(items, order);
  }
}

function main(): void {
  console.log(onlyPresent([[3], [1], [2]], (left, right) => left[0] - right[0]));
  console.log(direct([3, undefined, 1, undefined, 2], numbers));
  console.log(handsOn([undefined, 9, 4], numbers));
  const rows: { n: number | undefined }[] = [{ n: undefined }, { n: 6 }, { n: 5 }];
  console.log(byKey(rows, "n", numbers));
  const nulls = direct<number | null | undefined>([undefined, null, 2, 1], (left, right) => (left ?? 0) - (right ?? 0));
  const up: any = new Up();
  console.log(up.put([undefined, 16, 15], numbers));
  console.log(new Up().put([undefined, 18, 17], numbers));
  const sorts: any = new Sorts();
  console.log(sorts.put([undefined, 20, 19], numbers));
  const hands: any = new HandsOn();
  console.log(hands.put([undefined, 22, 21], numbers));
  console.log(nulls, asked > 0);
}

main();
