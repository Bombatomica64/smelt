// What each method of a pattern reads and writes in `lastIndex`.
const g = /a/g;
g.lastIndex = 2;
console.log("aaa".replace(g, "b"), g.lastIndex);
g.lastIndex = 2;
console.log("aaa".replaceAll(g, (m) => m.toUpperCase()), g.lastIndex);
const y = /a/y;
for (let i = 0; i < 4; i++) console.log("aab".replace(y, "-"), y.lastIndex);
const yg = /a/gy;
yg.lastIndex = 1;
console.log("aaba".replace(yg, "-"), yg.lastIndex, "baa".replace(yg, "-"));
for (let i = 0; i < 3; i++) console.log("aab".replace(y, () => "+"), y.lastIndex);
console.log("aaba".match(yg), "aaba".match(y), y.lastIndex);
const n = /b/;
n.lastIndex = 3;
console.log("abb".replace(n, "c"), n.lastIndex);
console.log("abba".search(y), y.lastIndex, "ba".search(y));
const from2 = /a/g;
from2.lastIndex = 1;
console.log([..."aaa".matchAll(from2)].map((m) => m.index).join(), from2.lastIndex);
console.log("aabab".split(/a/y).join("|"));

// The match itself, printed inside other values.
console.log("aaba".match(/(a)(z)?/y), { m: "aaba".match(/b/) }, ["aaba".match(/z/)]);
