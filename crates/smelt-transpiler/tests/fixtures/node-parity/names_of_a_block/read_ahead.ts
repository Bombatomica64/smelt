export {};
const outer = function (): number {
  const read = (): number => later + 1;
  const later = 4;
  return read();
};
function host(): number {
  function inner(): number {
    const read = (): number => later + 1;
    const later = 5;
    return read();
  }
  return inner();
}
console.log(outer(), host());
