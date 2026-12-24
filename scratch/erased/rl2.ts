type Dict = { [k: string]: Dict };
function dd(): number { const a: any = {}; a.me = a; let c = a as Dict; for (let i = 0; i < 3; i++) c = c["me"]; return Object.keys(c).length; }
console.log(dd());
