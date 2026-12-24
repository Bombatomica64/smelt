function g(ks: string[]): void { let r: Record<string, number> = {}; const f = (): void => { r['a'] = 1; }; f(); for (const k of ks) { r[k] = (r[k] ?? 0) + 1; } console.log(JSON.stringify(r)); }
g(['a', 'b', 'a']);
