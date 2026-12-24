// A parameter or a local that has the name of a module-level pattern.
const sep = /-/g;
export function clean(sep: RegExp, text: string): string {
  return text.replace(sep, "$&!");
}
export function viaModule(text: string): string {
  return text.replace(sep, "+");
}
sep.lastIndex = 1;
console.log(clean(/a/y, "aab"), sep.lastIndex);
console.log(viaModule("a-b-c"), sep.lastIndex);
sep.lastIndex = 2;
console.log("x-y".replace(sep, "_"), sep.lastIndex);
