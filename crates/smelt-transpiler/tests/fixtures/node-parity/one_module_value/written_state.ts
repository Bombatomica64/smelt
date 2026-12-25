let n = 0;
const h = { inc: () => ++n, now: () => n };
function r() { return h.inc(); }
r(); h.inc(); n += 5;
console.log(n, h.now(), r());
const log: string[] = [];
const say = { it: (s: string) => { log.push(s); return log.length; } };
function twice(s: string) { say.it(s); return say.it(s); }
twice('a'); say.it('b');
console.log(log.join(), log.length);
