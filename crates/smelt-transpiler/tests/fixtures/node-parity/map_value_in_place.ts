// The value a `Map` has for a key is read where it is for as long as nothing can write
// the `Map`. Each function writes it in another way, or by another name, before or after
// the last use.
interface Item { name: string; count: number; tags: string[] }
type Stock = Map<string, Item>;

const item = (name: string, count: number): Item => ({ name, count, tags: [name, name + '!'] });
const stock = (): Stock => new Map([['a', item('a', 1)], ['b', item('b', 2)], ['c', item('c', 3)]]);
const show = (found: Item): string => `${found.name}:${found.count}:${found.tags.join('+')}`;

function present(items: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  return show(found) + found.tags.length;
}

function truthy(items: Stock, key: string): string {
  const found = items.get(key);
  if (!found) return 'none';
  return found.name + found.name;
}

function chained(items: Stock, key: string): number {
  return (items.get(key)?.tags.length ?? -1) + (items.get(key)?.count ?? -10);
}

function asserted(items: Stock, key: string): string {
  try {
    const found = items.get(key)!;
    return found.tags[1]! + found.count;
  } catch (error) {
    return error instanceof TypeError ? 'TypeError' : 'other';
  }
}

function writtenAfter(items: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) {
    items.set(key, item(key, 0));
    return 'added';
  }
  const text = show(found);
  items.set(key, item(key + key, found.count + 1));
  return text;
}

function writtenBefore(items: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  items.set(key, item('new', 100));
  return show(found) + show(items.get(key)!);
}

function deleted(items: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  const was = items.delete(key);
  return `${was} ${show(found)} ${items.size}`;
}

function cleared(items: Stock, key: string): string {
  const found = items.get(key);
  items.clear();
  return found === undefined ? 'none' : `${show(found)} ${items.size}`;
}

function throughAnotherName(items: Stock, key: string): string {
  const other = items;
  const found = items.get(key);
  if (found === undefined) return 'none';
  other.delete(key);
  return show(found) + items.has(key);
}

function throughAParameter(items: Stock, others: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  others.set(key, item('other', 7));
  return show(found) + show(items.get(key)!);
}

function throughUnknown(items: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  (items as any).delete(key);
  return show(found) + items.size;
}

function inACallback(items: Stock, key: string, act: (seen: string) => void): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  act(found.name);
  return show(found) + items.size;
}

function inAClosure(items: Stock, key: string): string {
  const drop = (): void => { items.delete(key); };
  const found = items.get(key);
  if (found === undefined) return 'none';
  drop();
  return show(found) + items.size;
}

function whileWalked(items: Stock): string {
  let text = '';
  for (const key of ['a', 'x', 'b', 'a']) {
    const found = items.get(key);
    if (found === undefined) {
      items.set(key, item(key, 9));
      continue;
    }
    text += show(found) + ';';
    if (found.count > 1) items.delete(key);
  }
  return text + [...items.keys()].join();
}

function changedInPlace(items: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  found.count += 5;
  found.tags.push('new');
  return show(found) + show(items.get(key)!);
}

function kept(items: Stock, key: string): Item | undefined {
  const found = items.get(key);
  items.delete(key);
  return found;
}

function collected(items: Stock): Item[] {
  const all: Item[] = [];
  for (const key of ['c', 'z', 'a']) {
    const found = items.get(key);
    if (found) all.push(found);
  }
  items.clear();
  return all;
}

function replaced(items: Stock, key: string): string {
  let current = items;
  const found = current.get(key);
  if (found === undefined) return 'none';
  current = new Map();
  return show(found) + current.size;
}

function twice(items: Stock, first: string, second: string): string {
  let found = items.get(first);
  if (found === undefined) found = items.get(second);
  if (found === undefined) return 'none';
  return show(found);
}

function nested(groups: Map<string, Stock>, group: string, key: string): string {
  const inner = groups.get(group);
  if (inner === undefined) return 'no group';
  const found = inner.get(key);
  if (found === undefined) return 'no item';
  groups.delete(group);
  inner.delete(key);
  return show(found) + inner.size + groups.size;
}

function lists(groups: Map<number, string[]>, id: number): string {
  const names = groups.get(id);
  if (names === undefined) return 'none';
  let text = '';
  for (const name of names) {
    if (name === 'b') groups.set(id, ['replaced']);
    text += name;
  }
  return text + groups.get(id)!.join();
}

function generic<K, V>(values: Map<K, V>, key: K, act: () => void): V | string {
  const found = values.get(key);
  if (found === undefined) return 'none';
  act();
  return found;
}

function optional(values: Map<string, string | undefined>, key: string): string {
  const found = values.get(key);
  return found === undefined ? `none ${values.has(key)}` : found + found;
}

async function waited(items: Stock, key: string): Promise<string> {
  const found = items.get(key);
  if (found === undefined) return 'none';
  await Promise.resolve();
  return show(found) + items.size;
}

function removes(seen: Item, from: Stock): string {
  from.delete(seen.name);
  return show(seen) + from.size;
}

function givenWithItsMap(items: Stock, key: string): string {
  const found = items.get(key);
  if (!found) return 'none';
  return removes(found, items) + show(found);
}

function givenBeside(items: Stock, others: Stock, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  return removes(found, others) + show(found) + items.size;
}

function stores(seen: Item, into: Item[]): number {
  return into.push(seen);
}

function givenToKeep(items: Stock, key: string): string {
  const all: Item[] = [];
  const found = items.get(key);
  if (found === undefined) return 'none';
  const length = stores(found, all);
  items.clear();
  return length + show(all[0]!);
}

const doubled = (text: string, suffix = '?'): string => text + text + suffix;

function textGiven(texts: Map<string, string>, key: string): string {
  const text = texts.get(key);
  if (text === undefined) return 'none';
  return doubled(text) + doubled(text, text);
}

class Shelf {
  private readonly items = stock();
  take(key: string): string {
    const found = this.items.get(key);
    if (found === undefined) return 'none';
    this.remove(key);
    return show(found) + this.items.size;
  }
  private remove(key: string): void { this.items.delete(key); }
}

// `last` still refers to the value after a call looked at it.
function lookedAtBetween(items: Map<string, Item>, key: string): string {
  let last: Item = items.get('a')!;
  const found = items.get(key);
  if (found === undefined) return 'none';
  items.delete(key);
  last = found;
  const text = show(found);
  return text + show(last);
}

// The call that looks at the value also writes a list.
function noted(notes: string[], item: Item): void { notes.push(show(item)); }
function notedOf<T extends string | undefined>(notes: T[], item: Item, note: T): void { notes.push(note); console.log(show(item)); }
function notedValue(items: Map<string, Item>, key: string): string {
  const notes: string[] = [];
  const found = items.get(key);
  if (found === undefined) return 'none';
  noted(notes, found);
  notedOf(notes, found, 'n');
  items.delete(key);
  return notes.join() + items.size;
}

// `undefined` is a value of `unknown`: the call gets it.
function kind(value: unknown): string { return value === undefined ? 'undefined' : typeof value; }
function kindOf(value?: unknown): string {
  const same: unknown = value;
  return kind(value) + kind(same) + kind(value);
}
function kindIn(values: Map<string, unknown>, key: string): string { return kind(values.get(key)); }
function kindOfAny<T>(value: T | undefined): string { return kind(value) + kind(value); }

for (const key of ['b', 'x']) {
  console.log(lookedAtBetween(stock(), key), notedValue(stock(), key));
  console.log(present(stock(), key), truthy(stock(), key), chained(stock(), key), asserted(stock(), key));
  const items = stock();
  console.log(writtenAfter(items, key), show(items.get(key)!), items.size);
  console.log(writtenBefore(stock(), key), deleted(stock(), key), cleared(stock(), key));
  console.log(throughAnotherName(stock(), key), throughUnknown(stock(), key), inAClosure(stock(), key));
  const same = stock();
  console.log(throughAParameter(same, same, key), throughAParameter(stock(), stock(), key));
  const called = stock();
  console.log(inACallback(called, key, (seen) => { called.delete(seen); }), inACallback(called, 'a', () => {}));
  console.log(changedInPlace(stock(), key), kept(stock(), key)?.name, replaced(stock(), key), twice(stock(), key, 'c'));
  const inner = stock();
  console.log(nested(new Map([['g', inner]]), 'g', key), nested(new Map([['g', inner]]), 'h', key));
  console.log(new Shelf().take(key));
  const both = stock();
  console.log(givenWithItsMap(stock(), key), givenBeside(stock(), stock(), key), givenBeside(both, both, key));
  console.log(givenToKeep(stock(), key), textGiven(new Map([['b', 'q']]), key));
}
console.log(whileWalked(stock()), collected(stock()).map(show).join());
const groups = new Map([[1, ['a', 'b', 'c']]]);
console.log(lists(groups, 1), lists(groups, 2));
const values = new Map<string, string>([['k', 'v']]);
console.log(generic(values, 'k', () => { values.clear(); }), values.size, generic(values, 'k', () => {}));
console.log(optional(new Map([['u', undefined], ['s', 't']]), 'u'), optional(new Map([['s', 't']]), 's'), optional(new Map(), 'n'));
const later = stock();
const pending = waited(later, 'a');
later.clear();
pending.then((text) => { console.log(text); });
console.log(kindOf(), kindOf(1), kindOf(undefined), kindOf(null), kindOfAny<string>(undefined), kindOfAny('x'));
console.log(kindIn(new Map<string, unknown>([['k', 1], ['u', undefined]]), 'k'), kindIn(new Map(), 'k'), kindIn(new Map<string, unknown>([['u', undefined]]), 'u'));
