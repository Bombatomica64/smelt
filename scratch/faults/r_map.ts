function g(): void { let m = new Map<string, number>(); const f = (): void => { m.set('a', 1); }; f(); m.set('a', (m.get('a') ?? 0) + 1); m.set('b', (m.get('b') ?? 0) + 1); console.log([...m].join()); }
g();
