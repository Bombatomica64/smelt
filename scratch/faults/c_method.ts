class C { f = (): number => { try { console.log(3); } catch (e) { throw new Error('x'); } finally { return 1; } }; m(): number { try { } catch (e) { throw new Error('x'); } return 2; } }
const c = new C(); console.log(c.f(), c.m());
