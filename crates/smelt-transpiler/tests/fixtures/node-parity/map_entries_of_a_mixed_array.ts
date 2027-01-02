// `new Map([..])` where the array is not written as `[key, value]` pairs alone.
type Point = { x: number };
const first = new Map<string, number>([['a', 1], ['b', 2]]);
const pair: [string, number] = ['c', 3];
const show = <K, V>(map: Map<K, V>): string => [...map].map(([key, value]) => `${String(key)}=${JSON.stringify(value)}`).join();

const copied = new Map([...first]);
copied.set('a', 9);
console.log(show(copied), show(first), copied.size);
console.log(show(new Map([...first, ['b', 20], pair])));
console.log(show(new Map([['z', 0], ...first, ...copied])));
console.log(show(new Map([pair])), show(new Map([pair, ['d', 4]])), show(new Map([pair, pair])));
console.log(show(new Map<string, number | string>([...first, ['t', 'text']])));
const declared: Map<string, number | null> = new Map([...first, ['n', null]]);
console.log(show(declared), declared.get('n'), declared.get('none'));

function* entries(): Generator<[number, Point]> {
  yield [1, { x: 1 }];
  yield [2, { x: 2 }];
}
function inside(extra: [number, Point][], more: boolean): Map<number, Point> {
  const map = new Map([...entries(), ...extra, [3, { x: 3 }]]);
  console.log(show(new Map([...map, ...(more ? extra : [])])));
  return new Map([...map].filter(([key]) => key > 1));
}
const shared: Point = { x: 7 };
const filtered = inside([[7, shared]], true);
shared.x = 8;
console.log(show(filtered), filtered.get(7) === shared);

const make = (key: string): [string, number] => { console.log('made', key); return [key, key.length]; };
console.log(show(new Map([make('one'), ['two', 2], ...[make('three')], make('one')])));
console.log(show(new Map([...new Set([pair])])), show(new Map([...first.entries()])), show(new Map([...Object.entries({ k: 1, l: 2 })])));
const none: [string, number][] = [];
console.log(new Map([...none]).size, show(new Map([...none, ...none, pair])));
console.log(show(new Map([NaN, -0, 0, NaN].map((key, index): [number, number] => [key, index]))), show(new Map([...[1, 2].map((n) => [n, `${n}`] as const)])));

const weak = new WeakMap([[shared, 'shared'], ...[...filtered.values()].map((point): [Point, string] => [point, `x${point.x}`])]);
console.log(weak.get(shared), weak.has({ x: 8 }));
const index = new Map(Object.entries({ p: [1], q: [2, 3] }));
const inverted = new Map([...index].flatMap(([key, values]) => values.map((value): [number, string] => [value, key])));
console.log(show(inverted));
const unknowns: unknown = [['u', 1], ['v', [2]]];
if (Array.isArray(unknowns)) console.log(show(new Map([...unknowns])), show(new Map([...unknowns, ['w', 3]])));
