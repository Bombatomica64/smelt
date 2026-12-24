export {};
type Plain = { size: number };
function read(text: string): string {
  try {
    const raw: unknown = JSON.parse(text);
    const plain = { ...(raw as Plain) };
    plain.size += 1;
    return JSON.stringify(plain);
  } catch (error) {
    return "bad";
  }
}
console.log(read('{"id":7,"size":1}'), read("{"));
