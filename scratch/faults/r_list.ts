function g(): void { let r: Record<string, number[]> = {}; const f = (): void => { r['a'] = [1]; }; f(); (r['a'] ??= []).push(2); (r['b'] ??= []).push(3); console.log(JSON.stringify(r)); }
g();
