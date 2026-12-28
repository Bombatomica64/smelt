import type { Hash } from "node:crypto";

const path = await import("node:path");
console.log(path.join("a", "..", "b"), path.basename("/x/y.ts"));

const { dirname, extname: extension } = await import("path");
console.log(dirname("/x/y.ts"), extension("y.ts"));

console.log((await import("node:path")).join("c", "d"));
await import("node:path").then((m) => console.log(m.extname("q.ts")));
await import("node:url").then(({ URL }) => console.log(new URL("https://a.example/b?c=1").pathname));

async function digest(text: string): Promise<string> {
  const { createHash } = await import("node:crypto");
  const hash: Hash = createHash("sha256");
  return hash.update(text).digest("hex");
}
console.log(await digest("a"));

// The promise, the module and a function that asks for it go from hand to hand.
const late: Promise<typeof import("node:path")> = import("node:path");
console.log((await late).join("e", "f"));
const load = () => import("node:path");
console.log((await load()).join("g", "h"));
function parent(paths: typeof import("node:path"), file: string): string {
  return paths.dirname(file);
}
console.log(parent(await load(), "/i/j.ts"));
const [first, second] = await Promise.all([import("node:path"), import("node:crypto")]);
console.log(first.join("k", "l"), second.createHash("md5").update("a").digest("hex"));

const { EventEmitter } = await import("node:events");
const events = new EventEmitter();
events.on("said", (word: string) => console.log("heard", word));
events.emit("said", "hello");
const { Buffer: Bytes } = await import("node:buffer");
console.log(Bytes.from("hi").length);

let order = "";
const asked = import("node:path").then(() => (order += "b"));
order += "a";
await asked;
console.log(order);
