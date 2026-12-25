interface Node1 { name: string; pair: [Node1 | null, number] }
function make(i: number): number { const n: Node1 = { name: "n" + i, pair: [null, i] }; n.pair[0] = n; const again = n.pair; again[1]++; return n.pair[0].pair[1]; }
let sum = 0;
for (let i = 0; i < 2000; i++) sum += make(i);
console.log(sum);
