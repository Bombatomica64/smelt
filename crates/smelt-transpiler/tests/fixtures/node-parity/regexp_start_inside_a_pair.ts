// A search with `u` or `v` that starts between the halves of a surrogate pair
// starts at the pair.
const text = "K\u{1F600}\u{1F600}";

function exec(pattern: RegExp, start: number): void {
  pattern.lastIndex = start;
  const found = pattern.exec(text);
  const shown = found === null ? "null" : `${found.index} ${JSON.stringify(found[0])}`;
  console.log(`${pattern.source} ${pattern.flags} ${start}: ${shown}, then ${pattern.lastIndex}`);
}

// A start inside each pair, at the end, and past it.
const starts = [2, 4, 5, 6];
const patterns = [
  /./gu, /./yu, /./gv, /./yv, /./gyu, /./g, /./y,
  /(?:)/gu, /(?:)/yu, /(?:)/gyv,
  /(?:.){0,3}a/gu, /(?:.){0,3}a/yu, /(?:.){0,3}a/gv,
  /\ude00/gu, /\ude00/yu, /\ude00/g, /\ude00/y,
  /$/gu, /$/yu, /^/gu, /(?<=K)/gu, /(?<=K)/yu, /(?<=(.))/gu,
];
for (const pattern of patterns) {
  for (const start of starts) exec(pattern, start);
}

// The other methods, from a start inside the first pair.
for (const pattern of [/./gu, /(?:)/gu, /(?<=.)/gu, /./gyu, /(?:)/gyu, /(?:)/g]) {
  pattern.lastIndex = 2;
  const found: string[] = [];
  for (const match of text.matchAll(pattern)) found.push(`${match.index} ${match[0]}`);
  console.log(pattern.source, pattern.flags, JSON.stringify(found), pattern.lastIndex);
}
for (const pattern of [/./gu, /(?:)/gu, /./yu, /(?:)/yu, /(?<=.)/yu, /./gyu, /(?:)/gyu]) {
  pattern.lastIndex = 2;
  console.log(pattern.test(text), pattern.lastIndex);
  pattern.lastIndex = 2;
  console.log(JSON.stringify(text.replace(pattern, "-")), pattern.lastIndex);
  pattern.lastIndex = 2;
  console.log(text.replace(pattern, (part) => `<${part}>`), pattern.lastIndex);
  pattern.lastIndex = 2;
  console.log(JSON.stringify(text.match(pattern)), pattern.lastIndex);
  pattern.lastIndex = 2;
  console.log(text.search(pattern), pattern.lastIndex);
}

// An empty match in `split` steps over a whole pair.
console.log(JSON.stringify(text.split(/(?:)/u)), JSON.stringify(text.split(/(?:)/v)));
console.log(JSON.stringify(text.split(/(?<=.)/u)), JSON.stringify(text.split(/a*/u)));
console.log(JSON.stringify(text.split(/(?:)/)), JSON.stringify(text.split(/./u)));
console.log(JSON.stringify("\u{1F600}a\u{1F600}".split(/a|(?:)/u)));

// A back reference to half a pair does not match half of a whole one.
console.log(/(\ud83d)\1/u.exec("\ud83d" + "\u{1F600}") === null);
console.log(/(\ud83d)\1(?:.){0,3}a/u.test("\ud83d" + "\u{1F600}\u{1F600}"));
console.log(/(\ud83d)\1/u.exec("\ud83d\ud83d")?.index, /(\ud83d)\1/.exec("\ud83d" + "\u{1F600}")?.index);

// Lone halves are characters of their own.
const lone = "\ude00\ud83d\ud83d" + "\u{1F600}\ude00";
for (const pattern of [/./gu, /./yu, /(?:)/gu, /\ud83d/gu, /\ude00/yv]) {
  const ends: string[] = [];
  for (let start = 0; start <= lone.length; start++) {
    pattern.lastIndex = start;
    const found = pattern.exec(lone);
    ends.push(found === null ? "-" : `${found.index}+${found[0].length}`);
  }
  console.log(pattern.source, pattern.flags, ends.join(" "));
}

// Without `u` or `v` letters fold one by one: the Kelvin sign is not a k.
console.log(/k/i.test("\u212a"), /k/iu.test("\u212a"), /\w/i.test("\u212a"), /\w/iu.test("\u212a"));
console.log(new RegExp("^\\u{3}$").test("uuu"), /^\u{61}$/u.test("a"));

// A loop whose body can match nothing, inside another loop.
console.log(/(?:(?:(?:[a-z\u00e9]|(?!b))){0,3})*\B/m.exec("ab cd")?.index);
