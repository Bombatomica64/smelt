// Every ASCII character in `localeCompare` order, and texts of them in every
// kind of place: case is the last level, a control character counts for nothing,
// a text comes before one it begins.
const all: string[] = [];
for (let code = 0; code < 128; code++) all.push(String.fromCharCode(code));
const codes = (texts: string[]): string => texts.map((text) => text.charCodeAt(0)).join(" ");
console.log(codes([...all].sort((a, b) => a.localeCompare(b) || a.charCodeAt(0) - b.charCodeAt(0))));

const words = ["", "a", "A", "ab", "aB", "Ab", "AB", "abc", "a b", "a-b", "a_b", "a\u0001b", "a1", "a10", "a2", "é", "e", "E", "f", "aé", "ae", "l·", "l", "la", "z", "ä", "😀"];
console.log([...words].sort((a, b) => a.localeCompare(b)).map((word) => JSON.stringify(word)).join(" "));

let state = 1;
const next = (limit: number): number => {
  state = (state * 48271) % 2147483647;
  return state % limit;
};
const text = (limit: number): string => {
  let made = "";
  for (let left = next(7); left > 0; left--) made += limit === 128 ? all[next(128)] : "aAbB -_1".charAt(next(8));
  return made;
};
let sum = 0;
for (let round = 1; round <= 60000; round++) {
  const limit = round % 2 === 0 ? 128 : 8;
  const left = text(limit);
  const right = next(3) === 0 ? left + text(limit) : text(limit);
  sum = (sum * 31 + left.localeCompare(right) + 1) % 1000000007;
  if (round % 10000 === 0) console.log(round, sum);
}

// A text pattern that does not occur leaves the text, one that does is replaced.
const kept = "a.b.c";
console.log(kept.replace("x", "$&-"), kept.replaceAll("x", "-"), kept.replace(".", "[$&]"), kept.replaceAll(".", "$$"), kept);
console.log("".replace("", "x"), "ab".replaceAll("", "-"), "ab".replace("b", (found) => found + found), "ab".replaceAll("z", () => "never"));
