// A regex match is an array whose groups may be `undefined`. Joined with a list
// of strings it stays one.
function get(token: string): string {
  const pattern =
    token === "*"
      ? ["", "", "W"]
      : token === "/*"
        ? ["", "", "T"]
        : token.match(/^:([^{}]+)(?:\{(.+)\})?$/);
  if (!pattern) {
    return "none";
  }
  return pattern[1] + "|" + pattern[2] + "|" + (pattern[2] ? "re" : "plain") + "|" + (pattern[2] === undefined);
}
console.log(get("*"), get("/*"), get(":id"), get(":id{[0-9]+}"), get("x"));

const count = (s: string, on: boolean): number => (on ? s.match(/(a)(b)?/) : [])?.length ?? -1;
const flipped = (s: string, off: boolean): number => (off ? [] : s.match(/(a)(b)?/))?.length ?? -1;
console.log(count("a", true), count("a", false), count("z", true));
console.log(flipped("a", true), flipped("a", false), flipped("z", false));

const show = (s: string, on: boolean): string => {
  const parts = on ? s.match(/(a)(b)?/) : null;
  return parts ? parts.join("-") + parts.index : "no";
};
console.log(show("xa", true), show("xa", false), show("z", true));

// Used as the `string[]` TypeScript declares it to be, an unmatched group is no
// failure.
const [, a, b] = "ac".match(/(a)(b)?(c)/) as string[];
console.log(a, b ? "b" : "nob");
function parts(s: string): string[] {
  return s.match(/(a)(b)?(c)/) ?? [];
}
console.log(parts("ac").length, parts("zz").length, parts("ac")[2] ? "y" : "n");
const take = (xs: string[]): string => xs.length + (xs[2] ? "y" : "n");
console.log(take("ac".match(/(a)(b)?(c)/)!), take("abc".match(/(a)(b)?(c)/)!));
