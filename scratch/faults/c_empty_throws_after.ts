function g(): void { const f = (a: number): number => { try { } catch (e) { throw new Error('x'); } if (a > 1) { throw new Error('big'); } return 1; }; console.log(f(1)); try { f(2); } catch (e) { console.log((e as Error).message); } }
g();
