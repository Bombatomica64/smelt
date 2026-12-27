import { any1, anyList, bag, table, kinds, either, maybe, nested, holder, show } from './annotated.ts';
import first, { mixed, words, typed, counts, inner, same } from './asserted.ts';
import * as lib from './asserted.ts';

// Written by an importer, read by the declaring module.
any1.extra = 2;
any1.xs.push('x');
anyList.push('three');
bag.b = 'two';
bag['c'] = [3];
table.set('b', 'two');
kinds.add('two');
either.push('three');
maybe.push(null);
nested[0].push('in');
nested.push(['new']);
holder.items.push('late');
holder.tag = 't';
console.log(show());
console.log(JSON.stringify(any1), anyList.length, bag.b, table.size, kinds.has('two'), either[2], maybe[1], nested[2][0], holder.items[1], holder.tag);

// Written through every name of the constant.
mixed.unshift('zero');
mixed[1] = null;
words.push(3);
counts.splice(0, 1, 'one', { two: 2 });
inner.push('six');
lib.inner.push(null);
lib.mixed.push(undefined);
first.push([4]);
function keep(list: unknown[], value: unknown) { list.push(value); return list.length; }
console.log(keep(mixed, 'kept'), keep(words, 4.5));
console.log(mixed, words, typed, counts, inner, same === inner, first === mixed);
for (const value of mixed) console.log(typeof value);
console.log(typed.includes(1), typed.map((value) => typeof value).join());

// Written by the module that exports it.
export const ownList: unknown[] = [1, 2];
export const ownObject: any = { xs: [1] };
export const ownKinds: (string | number)[] = [1];
ownList.push('a');
ownObject.extra = 'e';
ownKinds.push('b');
console.log(ownList, ownObject, ownKinds);
