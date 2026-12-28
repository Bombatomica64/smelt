// A host class replaced by a class its function makes at each call.
const saved = globalThis.File;
function install(tag: string): void {
  //@ts-expect-error - an incomplete File
  globalThis.File = class File extends Blob {
    static made = 0;
    name: string;
    constructor(chunks: any[], filename: string, options?: BlobPropertyBag) {
      super(chunks, options);
      File.made++;
      this.name = tag + ":" + filename + ":" + File.made;
    }
  };
}
install("a");
const one = new File(["content"], "x.txt");
const again = new File(["content"], "y.txt");
console.log(one.name, again.name);
install("b");
const two = new File(["ab"], "x.txt", { type: "text/plain" });
console.log(two.name);
globalThis.File = saved;
console.log(new File(["abc"], "z").name);
