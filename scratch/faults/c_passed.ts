function run(h: () => number): number { return h(); }
console.log(run(() => { try { } catch (e) { throw new Error('x'); } return 1; }), run(() => { try { console.log(1); } catch (e) { throw e; } finally { return 5; } }));
