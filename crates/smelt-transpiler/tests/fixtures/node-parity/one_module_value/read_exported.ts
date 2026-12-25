import { falsey, bag, any1, typed, rows, giver, own, whole } from './exported.ts';
const same = whole();
console.log(same[0] === falsey, same[1] === bag, same[2] === any1, same[3] === typed, same[4] === rows);
const parts = own();
console.log(parts[0] === falsey[0], parts[1] === bag.xs, parts[2] === any1.xs, parts[3] === typed.xs, parts[4] === rows[0]);
console.log(giver.bag() === bag, giver.any1() === any1, giver.typed() === typed, giver.rows() === rows);
bag.extra = 1; typed.o.n = 7; rows.push([3]);
giver.any1().xs.push(4); giver.typed().xs.push(5); giver.rows()[0].push(6);
function look() { return JSON.stringify([falsey, bag, any1, typed, rows]); }
console.log(look());
console.log(JSON.stringify(whole()), falsey.length);
