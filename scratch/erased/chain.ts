interface Chain { id: number; next: Chain; }
function chain(): number {
  const a = { id: 1 } as Chain; a.next = a;
  let c = a; let s = 0;
  for (let i = 0; i < 4; i++) { s += c.id; c = c.next; }
  return s;
}
console.log(chain());
