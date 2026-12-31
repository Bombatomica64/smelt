export {};
function params(cb: (n: number) => number): string {
  const first = cb(1);
  { const cb = (s: string): string => s + "?"; console.log(cb("in")); }
  if (first > 0) { const cb = function (s: string): string { return s + "f"; }; console.log(cb("fn")); }
  for (const k of ["a"]) { const cb = (s: string): string => cb2(s) + k; const cb2 = (s: string): string => s + "2"; console.log(cb("lp")); }
  return String(cb(2));
}
console.log(params((n) => n + 1));
let count = 0;
const bump = (): number => { count += 1; return count; };
{ const bump = (): string => "inner"; console.log(bump()); }
bump(); bump();
console.log(count, bump());
function rec(): string {
  const down = (n: number): number => (n <= 0 ? 0 : down(n - 1) + 1);
  { const down = (n: number): string => (n <= 0 ? "." : down(n - 1) + "."); console.log(down(2)); }
  return String(down(3));
}
console.log(rec());
switch (count) { case 3: { const bump = (): boolean => true; console.log(bump()); break; } default: break; }
console.log(bump());
const nested = (): number => { const v = (): number => 1; const w = (): number => { const v = (): number => 5; return v(); }; return v() * 10 + w(); };
console.log(nested());
