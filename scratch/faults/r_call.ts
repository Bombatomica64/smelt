function g(): void { let r: Record<string, number> = {}; const f = (): number => { r['a'] = 10; return 3; }; r['a'] = (r['a'] ?? 0) + f(); console.log(r['a']); }
g();
