function g(): void { let r: Record<string, number> = {}; const f = (k: string): void => { r[k] = (r[k] ?? 0) + 1; }; f('a'); f('a'); f('b'); console.log(JSON.stringify(r)); }
g();
