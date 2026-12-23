async function paused(): Promise<string> { await null; return "resumed"; }
async function caught(): Promise<string> { try { await null; return "in"; } catch { return "out"; } }
async function valued(): Promise<void> { const a = await null; const b = await undefined; console.log(a, b, a === null, b === undefined); }
paused().then((t) => console.log(t)).then(caught).then((t) => console.log(t)).then(valued);
