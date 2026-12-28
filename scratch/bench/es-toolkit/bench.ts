import { isEqual } from './predicate/isEqual.ts';
import { cloneDeep } from './object/cloneDeep.ts';
import { groupBy } from './array/groupBy.ts';
import { sortBy } from './array/sortBy.ts';
import { uniqWith } from './array/uniqWith.ts';
const make = (n: number): any => ({ id: n, name: 'user ' + n, tags: ['a', 'b', 'c' + n], at: { x: n, y: { z: [n, n + 1, null] } } });
const rows: any[] = []; for (let i = 0; i < 60; i++) rows.push(make(i));
const nums: { k: number; g: string }[] = []; for (let i = 0; i < 400; i++) nums.push({ k: (i * 7919) % 401, g: 'g' + (i % 9) });
let hits = 0;
for (let r = 0; r < 60; r++) {
  const copy = cloneDeep(rows);
  if (isEqual(copy, rows)) hits++;
  hits += Object.keys(groupBy(nums, (n) => n.g)).length;
  hits += sortBy(nums, ['k'])[3]!.k;
  hits += uniqWith(nums, (a, b) => a.k === b.k).length;
}
console.log(hits);
