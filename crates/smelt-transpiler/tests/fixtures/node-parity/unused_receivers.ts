// Calls that answer their own receiver, with the answer unused, used and chained.
const seen = new Set<number>();
const twin = seen;
seen.add(3);
seen.add(1);
seen.add(3).add(2);
const same = seen.add(9);
console.log([...twin].join(), same === seen, seen.size);

const names = new Map<string, number[]>();
names.set('a', [1]);
names.set('b', []).set('c', [2]);
names.get('a')!.push(5);
console.log([...names].map(([key, value]) => `${key}:${value.join('+')}`).join());

// A `sort` whose answer is unused still orders as JavaScript does: by text.
const numbers = [10, 9, 1, 100, 25];
const alias = numbers;
numbers.sort();
console.log(alias.join());
numbers.sort((left, right) => left - right);
console.log(alias.join());
numbers.reverse();
numbers.sort().reverse();
console.log(alias.join(), numbers.reverse() === alias);
const mixed: (number | string)[] = ['b', 10, 9, 'a'];
mixed.sort();
console.log(mixed.join());

const slots = [1, 2, 3, 4, 5];
slots.fill(0, 1, 3);
slots.copyWithin(0, 3);
console.log(slots.join(), slots.fill(7).join());

const target: Record<string, number> = { a: 1 };
const view = target;
Object.assign(target, { b: 2 }, { a: 3 });
console.log(JSON.stringify(view), Object.assign(target, { c: 4 }) === view);

class Bag {
  items = new Set<string>();
  counts = new Map<string, number>();
  put(name: string): this {
    this.items.add(name);
    this.counts.set(name, (this.counts.get(name) ?? 0) + 1);
    return this;
  }
}
const bag = new Bag();
bag.put('x').put('y');
bag.put('x');
console.log([...bag.items].join(), [...bag.counts.values()].join());

// The item reads the set it goes into.
const growing = new Set<number>([1]);
growing.add(growing.size + 1);
growing.add(growing.size + 1);
const each = (value: number) => { growing.add(value); };
[7, 8].forEach(each);
[7, 9].forEach((value) => growing.add(value));
console.log([...growing].join());
