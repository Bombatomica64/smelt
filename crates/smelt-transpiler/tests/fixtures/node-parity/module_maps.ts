import { look, both, walk, total, copy, open, same } from './maps.ts';

// Read and written across modules.
open.set('late', 2);
console.log(look('a'), look('q'), both(), walk(), total, copy(), [...open], open.size, same());
console.log(open);

// Written by one function, spread by another.
const written = new Map([["a", 1]]);
function show() { return [...written]; }
function add() { written.set("b", 2); }
add();
console.log(show());

// A `Map` of untyped values has its own entries only.
function untyped() {
  const table: Map<string, unknown> = new Map<string, unknown>([['a', 1]]);
  table.set('__proto', 'x');
  let walked = '';
  for (const [key, value] of table) walked += key + String(value);
  return [JSON.stringify([...table]), [...table.keys()].join(), [...table.values()].length, [...table.entries()][1][0], walked, Array.from(table).length, Object.keys(table).length];
}
console.log(untyped());
