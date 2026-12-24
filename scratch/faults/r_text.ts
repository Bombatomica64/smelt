function g(): void { let r: Record<string, string> = {}; const f = (): void => { r['a'] = 'x'; }; f(); r['a'] = (r['a'] ?? '') + 'y'; r['b'] = (r['b'] ?? 'n') + 'y'; console.log(r['a'], r['b']); }
g();
