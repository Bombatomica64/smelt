async function f(): Promise<void> { console.log("a"); console.log(await Promise.resolve(1)); }
async function g(): Promise<void> { console.log(await new Response("x").text()); }
async function h(): Promise<void> { console.log(await new Response("[1]").json()); }
async function i(): Promise<void> { console.log((await new Response("x").arrayBuffer()).byteLength); }
f(); g(); h(); i();
console.log("sync");
