type Entry = [string, number];
type Deep = [Entry, string, boolean];
const e: Entry = ["a", 1];
const same = e;
same[1] = 2;
const deep: Deep = [e, "z", true];
const deepAlias = deep;
deepAlias[2] = false;
{
  const [[name, count], tag, on] = deep;
  console.log(name.toUpperCase(), count + 1, tag.length + count, !on);
  const [[, n = 7], ...rest] = deep;
  console.log(n + 1, rest.length, rest);
  const [, ...tail] = e;
  console.log(tail.map((t) => t + 1));
}
let k = "", v = 0;
[k, v] = e;
console.log(k + v, v + 1);
function read([name, count]: Entry): string { return name.repeat(count); }
const arrow = ([name, count]: Entry): number => name.length + count;
console.log(read(e), arrow(e), [e, same].map(([a, b]) => a + (b + 1)).join());
for (const [[name, count], tag] of [deep]) console.log(name + tag, count * 2);
const grouped = [e, same].reduce((sum, [, b]) => sum + b, 0);
console.log(grouped, e === deep[0], deep === deepAlias);
const [first, second] = [e, same];
console.log(first === second, first[1] + second[1]);
const opt: [string, number?] = ["o"];
const optAlias = opt;
const [o, maybe = 9] = opt;
optAlias[1] = 4;
const [, now = 9] = opt;
console.log(o, maybe + 1, now + 1);
