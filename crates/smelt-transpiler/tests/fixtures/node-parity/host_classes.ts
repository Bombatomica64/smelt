import * as url from "node:url";
import * as events from "node:events";
import * as buffer from "node:buffer";
import { URL as Link } from "node:url";
import { EventEmitter as Emitter } from "node:events";
import crypto from "node:crypto";

console.log(new url.URL("https://a.example/b").pathname, new Link("https://a.example/c").pathname);

function host(link: url.URL): string {
  return link.host;
}
console.log(host(new Link("https://b.example/")));

const first = new events.EventEmitter();
const second = new Emitter();
for (const emitter of [first, second]) {
  emitter.on("said", (word: string) => console.log("heard", word));
}
first.emit("said", "one");
second.emit("said", "two");
console.log(first instanceof Emitter, second instanceof events.EventEmitter);
console.log(buffer.Buffer.from("hi").length);
console.log(crypto.createHash("md5").update("a").digest("hex"));

// The name can be bound to something else where the class is not read.
function size(Buffer: number[]): number {
  return Buffer.length;
}
console.log(size([1, 2, 3]));
