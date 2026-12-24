async function g(): Promise<void> { const f = async (): Promise<number> => { try { } catch (e) { throw new Error('x'); } return 1; }; console.log(await f()); }
g();
