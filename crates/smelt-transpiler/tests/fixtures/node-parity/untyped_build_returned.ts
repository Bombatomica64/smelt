export {};
type Plain = { size: number };
function load(text: string): Plain { const v: unknown = JSON.parse(text); return v as Plain; }
function grow(p: Plain): Plain { return { ...p, size: p.size + 1 }; }
console.log(JSON.stringify(grow(load('{"id":7,"size":1}'))), load('{"id":7,"size":1}'));
