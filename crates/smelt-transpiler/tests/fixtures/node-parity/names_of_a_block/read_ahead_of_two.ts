export {};
function early(): string {
  const read = (): number => later;
  { let later = "in"; later += "!"; console.log(later); }
  if (true) { const later = [1]; console.log(later); }
  let later = 4;
  later += 1;
  return String(read()) + later;
}
console.log(early());
{
  const read = (): string => tag() + value;
  { const tag = (): number => 1; const value = 2; console.log(tag() + value); }
  const tag = (): string => "outer";
  const value = "v";
  console.log(read());
}
