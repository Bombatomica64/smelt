import api, { hit, table, now, next } from './state.ts';
hit(1); table.twice(2); table.hit(3);
console.log(table.count(0), api.state().hits.length, hit(4), api.state().hits.join());
const before = now[0]();
const after = next();
console.log(before.id, after.id, now[0]() === after, now[0]().id);
function viaFn() { return api.state(); }
viaFn().hits.push(9);
console.log(table.count(0), viaFn() === api.state());
