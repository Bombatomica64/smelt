// An assignment of an always-present value to a `T | undefined` variable
// narrows later reads to `T`, at module level and in a function; a value
// that may be absent keeps the optional (near-miss).
var list: number[] | undefined;
list = [1, 2];
console.log(list.join(","), list.slice(1).join("+"), list.map((x) => x * 2).join(" "));
function local(): string {
  let words: string[] | undefined;
  words = "a b".split(" ");
  return words.join("|") + words.length;
}
console.log(local());
function maybe(n: number): number[] | undefined { return n > 0 ? [n] : undefined; }
let other: number[] | undefined;
other = maybe(0);
console.log(other === undefined, other?.join(","));
other = maybe(3);
console.log(other?.join(","));
other = [4, 5];
other.push(6);
console.log(other.join(","));
let named: string | null = null;
named = "x" + 1;
console.log(named.toUpperCase());
