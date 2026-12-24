function g(): void { let r: Record<string, number> = {}; const f = (): void => { r['a'] = 1; }; f(); r['a'] ??= 7; r['b'] ??= 8; console.log(JSON.stringify(r)); }
g();
