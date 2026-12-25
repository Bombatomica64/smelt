const re = /a/g;
const uses = { re: () => re, hit: (s: string) => re.test(s) };
function again(s: string) { return uses.hit(s); }
console.log(uses.hit('aa'), re.lastIndex, again('aa'), uses.re().lastIndex, uses.re() === re, again('aa'));
const when = new Date(0);
const clock = { get: () => when };
function shift() { clock.get().setTime(5); }
shift();
console.log(when.getTime(), clock.get() === when);
const flags = new Set<string>(['x']);
const sets = [() => flags, () => new Set(flags)];
function addAll() { sets[0]().add('y'); sets[1]().add('z'); }
addAll();
console.log([...flags].join(), sets[0]() === flags, sets[1]() === flags);
const bytes = new Uint8Array(2);
const mem = { at: () => bytes };
function put() { mem.at()[1] = 7; }
put();
console.log(bytes[0], bytes[1], mem.at() === bytes);
