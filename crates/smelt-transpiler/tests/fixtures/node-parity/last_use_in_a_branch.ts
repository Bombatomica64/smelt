// The last use of an element or a `Map` value is in the branches of a choice, and
// the list or the `Map` is written right after it. Which branch runs decides nothing:
// the borrow has ended in both.
interface Item { count: number; name: string; tags: string[] }

const cut = (items: Map<string, Item>, key: string): void => { items.delete(key); };
const grow = (items: Item[]): void => { items.push(make('new')); };
const bump = (item: Item): void => { item.count += 1; };
const make = (name: string): Item => ({ count: 1, name, tags: [name, name] });

function stock(): { items: Map<string, Item>; list: Item[]; shared: Item } {
  const shared = make('a');
  const items = new Map<string, Item>([['a', shared], ['b', make('b')]]);
  bump(shared);
  return { items, list: [shared, make('b')], shared };
}

function inBoth(items: Map<string, Item>, flag: boolean): string {
  const item = items.get('a');
  if (item === undefined) return 'none';
  const text = flag ? item.name : item.name + '!';
  cut(items, 'a');
  return text + items.size;
}

function inOne(items: Map<string, Item>, flag: boolean): string {
  const item = items.get('a');
  if (item === undefined) return 'none';
  const text = flag ? item.name : 'other';
  cut(items, 'a');
  return text + items.size;
}

function afterOthers(items: Map<string, Item>, flag: boolean): string {
  const item = items.get('a');
  if (item === undefined) return 'none';
  let text: string;
  if (flag) {
    const first = item.name + '-';
    text = first + item.tags.length;
  } else {
    const second = item.count * 2;
    text = item.name + second;
  }
  cut(items, 'a');
  return text + items.size;
}

function nested(items: Map<string, Item>, flag: boolean, other: boolean): string {
  const item = items.get('a');
  if (item === undefined) return 'none';
  const text = flag ? (other ? item.name : item.name + '?') : item.name + '!';
  cut(items, 'a');
  return text + items.size;
}

function ofAList(list: Item[], flag: boolean): string {
  let text = '';
  for (let at = 0; at < list.length; at++) {
    const item = list[at]!;
    const part = flag ? item.name : item.name + '!';
    if (list.length < 4) grow(list);
    text += part;
  }
  return text + list.length;
}

function firstOfAList(list: Item[], flag: boolean): string {
  if (list.length === 0) return 'none';
  const item = list[0]!;
  const text = flag ? item.name : item.name + '!';
  grow(list);
  return text + list.length;
}

for (const flag of [true, false]) {
  console.log(inBoth(stock().items, flag), inOne(stock().items, flag), afterOthers(stock().items, flag));
  console.log(nested(stock().items, flag, true), nested(stock().items, flag, false));
  console.log(ofAList(stock().list, flag), firstOfAList(stock().list, flag), stock().shared.count);
}
