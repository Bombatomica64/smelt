export {};
{
  const other = 9;
  function local(): void { const l = [1]; console.log(l.length); }
  local(); console.log(other);
}
const l: any = [1, 2];
const grow = () => { l.push(3); return 1; };
console.log(grow(), l);
