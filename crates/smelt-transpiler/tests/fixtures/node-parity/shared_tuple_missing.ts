interface P { x: number }
const line: [P, P] = [{ x: 1 }, { x: 2 }];
let i = 1;
console.log(line[1 - i].x);
line[0].x += 4;
line[1].x = 7;
console.log(line[0].x, line[1].x);
const none: [string, number] = ["a", 1];
const alias = none;
none.length = 0 as 2;
function attempt(f: () => unknown): void { try { console.log(f()); } catch (e) { console.log(e instanceof TypeError); } }
attempt(() => alias[0].toUpperCase());
attempt(() => { const [a] = alias; return a.length; });
attempt(() => { const [a] = alias; return a; });
