function g(): void { let r: Record<number, number> = {}; const f = (): void => { r[3] = 1; }; f(); r[3] = (r[3] ?? 0) + 1; r[4] = (r[4] ?? 5) + 1; console.log(JSON.stringify(r)); }
g();
