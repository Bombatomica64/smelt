async function g(): Promise<void> { const f = async (a: number): Promise<number> => { try { if (a > 0) { throw new Error('t'); } } catch (e) { throw new Error('x'); } finally { return a; } }; console.log(await f(0), await f(1)); }
g();
