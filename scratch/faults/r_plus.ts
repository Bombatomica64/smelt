function g(): void { let r: Record<string, number> = { a: 1 }; const f = (): void => { r['a'] = 5; }; f(); r['a'] += 2; r['a']++; console.log(r['a']); }
g();
