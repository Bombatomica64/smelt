function padded(names: string[], use: (...args: any[]) => any): string {
  let out = "";
  for (let i = 0; i < use.length; i++) out += names[i];
  return out;
}
function plain(use: (...args: any[]) => any): string {
  return use.length === 0 || use.length === 1 ? "short" : "long";
}
console.log(padded(["a", "b", "c"], (a: string, b: string) => a + b));
console.log(plain((a: string, b: string) => a + b), plain(() => 1));
