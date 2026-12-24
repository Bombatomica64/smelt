function g(): void { let r: Record<string, Record<string, number>> = {}; const f = (): void => { r['c'] = { z: 1 }; }; f(); r['c']!['z'] = (r['c']!['z'] ?? 0) + 1; console.log(JSON.stringify(r)); }
g();
