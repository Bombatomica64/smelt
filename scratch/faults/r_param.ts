function g(r: Record<string, number>): void { const f = (): void => { r['c'] = 1; }; f(); r['a'] = (r['a'] ?? 0) + 1; }
const q: Record<string, number> = {}; g(q); g(q); console.log(JSON.stringify(q));
