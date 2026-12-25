import { prims, empty, kinds, uniq, all } from './lists.ts';
const seen = all();
console.log(seen[0] === prims, seen[1] === empty, seen[2] === kinds, seen[3] === uniq, prims === prims);
kinds.push(3);
prims.reverse();
uniq.add('late');
function show() { return [JSON.stringify(prims), kinds.length, uniq.size, empty.length].join(' '); }
console.log(show(), JSON.stringify(all()[0]), (all()[3] as Set<unknown>).size, prims.length, kinds.join());
