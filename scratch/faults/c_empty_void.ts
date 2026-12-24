function g(): void { const f = (): void => { try { } catch (e) { throw e; } console.log('v'); }; f(); }
g();
