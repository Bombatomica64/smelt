interface H { r: Record<string, number> }
function g(): void { let h: H = { r: {} }; const f = (): void => { h.r['c'] = 1; }; f(); h.r['a'] = (h.r['a'] ?? 0) + 1; console.log(JSON.stringify(h)); }
g();
