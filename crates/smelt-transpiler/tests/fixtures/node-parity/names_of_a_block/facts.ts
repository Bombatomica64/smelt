export {};
{
  const first = "one"; const second = 2;
  function dated(): string { const d = new Date(0); const e: any = 5; return d.toISOString() + e; }
  const arrow = (): string => { const d2 = new Date(1); const e2: any = "x"; return d2.toISOString() + e2; };
  console.log(dated(), arrow(), first, second, typeof first, String(first), `${first}${second}`, first + second, JSON.stringify([first, second]));
}
function outer(): void {
  const n = 3; let m = "s";
  function inner(): Date { const d = new Date(5); let q: any = 1; q = "z"; console.log(q); return d; }
  m = "t"; console.log(n + 1, m + inner().getTime(), n < 4, m === "t", String(n), n);
  { function inner(): string { const n = "deep"; return n; } console.log(inner(), n); }
  function self(k: number): number { const n = k * 2; return k > 0 ? self(k - 1) + n : 0; }
  console.log(self(3), n);
}
outer();
