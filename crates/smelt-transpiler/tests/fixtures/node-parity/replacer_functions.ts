// A replacer function with every kind of pattern.
const digits = /(\d)(x)?/g;
console.log("a1b2x".replace(digits, (all, d, x, at, text) => `[${all}|${d}|${x}|${at}|${text}]`));
console.log("a.b.c".replaceAll(".", (m, at, text) => m + at + text.length), "a.b".replace(".", () => "$&"));
function shout(m: string): string { return m.toUpperCase() + "!"; }
console.log("abab".replace("b", shout), "abab".replaceAll("b", shout), "abab".replace(/b/g, shout));
function by(p: RegExp, text: string): string { return text.replace(p, shout); }
console.log(by(/a/, "aa"), by(/a/g, "aa"), by(/a/y, "ba"));
function sep(p: string, text: string): string { return text.replaceAll(p, (m) => `<${m}>`); }
console.log(sep("+", "1+2+3"), sep("", "ab"));
console.log("aXbx".replace(new RegExp("x", "gi"), "-"), "a.b".replace(new RegExp("\\."), "$&$&"), "abc".replace(RegExp("B", "i"), (m) => m + m));
const letter: string = ["b", "z"][0];
console.log("abc".replace(new RegExp(letter), "_"), "abcb".replace(new RegExp(letter, "g"), "_"));
console.log("2020-01".replace(/(?<y>\d+)-(?<m>\d+)/, "$<m>/$<y>/$<q>"), "ab".replace(/a/, "$<n>"), "ab".replace(/(a)/, "$1$2$01"));
console.log("ab".replace(/(?:)/gy, "-"), "😀a".replace(/(?:)/gu, "-").length, "😀a".replace(/(?:)/guy, "-").length);
let n = 0;
console.log("aaa".replaceAll("a", () => String(n++)), n);
// A pattern held by a local.
function marked(text: string): string {
  const re = /(\d)(x)?/g;
  return text.replace(re, (all, d, x) => `[${all}|${d}|${x}]`);
}
function either(text: string): string {
  let re = /(\d)/g;
  if (text === "q") re = /(\d)(x)/g;
  return text.replace(re, (all) => `[${all}]`);
}
console.log(marked("1x2"), either("1x2"), either("q"));
