// A generic function kept in a variable writes the caller's list.
interface Item { a: number }
{
  const add = <T>(list: T[], item: T): number => list.push(item);
  const numbers: number[] = [];
  add<number>(numbers, 1);
  numbers.push(2);
  const kept = [add];
  kept[0]!(numbers, 3);
  console.log(numbers.join(), numbers.length);
  const items: Item[] = [];
  const item: Item = { a: 1 };
  add<Item>(items, item);
  item.a = 2;
  console.log(items.length, items[0]?.a, items[0] === item);
  try {
    add<Item>(items, { a: 5 });
  } catch {
    console.log("threw");
  }
  console.log(items.map((one) => one.a).join());
}
