function g(): void { let r: Record<string, number> = {}; const f = (): void => { r = { c: 1 }; }; f(); r['a'] = (r['a'] ?? 0) + 1; console.log(r['a'], r['c']); }
g();
