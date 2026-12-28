import { filter } from './filter';
import { groupBy } from './groupBy';
import { map } from './map';
import { mapValues } from './mapValues';
import { pipe } from './pipe';
import { sortBy } from './sortBy';
import { uniqueBy } from './uniqueBy';
const rows: { k: number; g: string }[] = []; for (let i = 0; i < 400; i++) rows.push({ k: (i * 7919) % 401, g: 'g' + (i % 9) });
let hits = 0;
for (let r = 0; r < 300; r++) {
  hits += pipe(rows, map((x) => x.k * 2), filter((x) => x % 3 === 0), map((x) => x + 1)).length;
  hits += Object.keys(mapValues(groupBy(rows, (x) => x.g), (v) => v.length)).length;
  hits += sortBy(rows, (x) => x.k)[3]!.k;
  hits += uniqueBy(rows, (x) => x.g).length;
}
console.log(hits);
