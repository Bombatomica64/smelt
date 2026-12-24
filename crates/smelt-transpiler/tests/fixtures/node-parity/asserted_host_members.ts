// A host value read as an object type through an assertion.
const source: unknown = new Blob(["hello"], { type: "text/plain" });
if (source instanceof Blob) {
  console.log((source as { type: string }).type);
  console.log((source as { size: number }).size);
  const sized = source as { size: number };
  console.log(sized.size);
}
const bytes: unknown = new Uint8Array([1, 2, 3]);
if (bytes instanceof Uint8Array) {
  console.log((bytes as { byteLength: number }).byteLength);
}
