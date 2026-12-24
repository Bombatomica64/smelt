// `replace` and `replaceAll`: replacement patterns, and what they do to `lastIndex`.
console.log("a.a".replaceAll(".", "$&$&"), "john".replace("jo", "$$1"), "abc".replace("b", "[$`|$'|$&]"), "abc".replace("b", "$1$<n>$"));
console.log("abc".replaceAll("", "$`-"), "aXbX".replaceAll("X", "$'"), "abc".replace("z", "$&"));
const by: string = ["$&!", "$$"][0];
console.log("aba".replaceAll("a", by), "aba".replace("a", by));
function rep(text: string, from: string, to: string): string { return text.replace(from, to) + "|" + text.replaceAll(from, to); }
console.log(rep("x.y.z", ".", "$$"), rep("x.y.z", ".", "<$&>"));
console.log("aba".replaceAll("a", (m) => m + "$&"), "aba".replace("a", () => "$$"));
