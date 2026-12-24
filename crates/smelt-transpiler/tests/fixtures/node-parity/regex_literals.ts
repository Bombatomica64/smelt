// Each evaluation of a regex literal makes a new object, with its own `lastIndex`.
function word(): RegExp {
  return /\w+/g;
}
const one = word();
const two = word();
console.log("identity", one === two, one === one, word() === word());
one.exec("alpha beta");
console.log("own index", one.lastIndex, two.lastIndex, word().lastIndex);

function first(text: string): string {
  const pattern = /\d+/g;
  const found = pattern.exec(text);
  return `${found ? found[0] : "none"}@${pattern.lastIndex}`;
}
console.log("left non-zero", first("ab12cd345"), first("ab12cd345"), first("7"));

function sticky(text: string): string {
  const pattern = /a/y;
  const seen: string[] = [];
  while (pattern.test(text)) seen.push(String(pattern.lastIndex));
  return `${seen.join(",")}/${pattern.lastIndex}`;
}
console.log("sticky", sticky("aab"), sticky("aaa"), sticky("ba"));

const kept: RegExp[] = [];
for (let i = 0; i < 3; i++) {
  const pattern = /o/g;
  pattern.lastIndex = i;
  console.log("in a loop", i, pattern.test("foo boo"), pattern.lastIndex);
  kept.push(pattern);
}
console.log("kept", kept.map((p) => p.lastIndex).join(), kept[0] === kept[1]);
kept[0].lastIndex = 9;
console.log("changed", kept.map((p) => p.lastIndex).join());

// The same text with other flags is another pattern.
const cases = ["Abc", "abc"];
for (const text of cases) console.log("flags", /^a/.test(text), /^a/i.test(text), /a\/b/.source, /x/gi.flags);

let total = 0;
for (let i = 0; i < 50; i++) if (/^[a-z]+(\d)5$/.test(`k${i}`)) total++;
console.log("total", total);

// A `new RegExp` of two literal texts is a new object each time too.
function spelled(): RegExp {
  return new RegExp("b+", "g");
}
const left = spelled();
const right = spelled();
console.log("spelled", left.test("abba"), left.lastIndex, right.lastIndex, left === right);

// What a literal reads back.
console.log("text", new RegExp("").source, new RegExp("a/b[/]").source, JSON.stringify(new RegExp("a\n").source));
console.log("flags in order", new RegExp("a", "yig").flags, /a/mgi.flags);

// Two groups of one name, in two alternatives, are a valid pattern.
const alternatives = /(?<n>a)|(?<n>b)/g;
console.log("alternatives", alternatives.source, alternatives.flags);
