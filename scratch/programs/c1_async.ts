async function g(): Promise<void> { const f = async (a: number): Promise<number> => { const h = (): number => a; await null; a = a + 1; return h(); }; console.log(await f(5)); } void g();
