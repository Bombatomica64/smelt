export {};
type Plain = { size: number };
function read(text: string): string {
  try {
    const raw: unknown = JSON.parse(text);
    const plain = raw as Plain;
    const grown: Plain = { ...plain, size: plain.size + 1 };
    return JSON.stringify(grown);
  } catch (error) {
    return "bad";
  }
}
console.log(read('{"id":7,"size":1}'), read("{"));
