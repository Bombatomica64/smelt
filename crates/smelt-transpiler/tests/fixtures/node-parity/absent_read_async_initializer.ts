// Module bindings an `async` initializer assigns: awaited, its whole body has
// run; not awaited, what it assigns before its first `await` has; and
// `await Promise.all([...])` has run every body it waits for.
let ready: number;
let started: string;
let left: number;
let right: string;

async function load(): Promise<void> {
  await Promise.resolve();
  ready = 1;
}
async function start(): Promise<void> {
  started = "started";
  await Promise.resolve();
}
async function loadLeft(): Promise<void> {
  await Promise.resolve();
  left = 3;
}
const loadRight = async (): Promise<void> => {
  await Promise.resolve();
  right = "right";
};

function getReady(): number {
  return ready;
}
function getStarted(): string {
  return started;
}
function getBoth(): string {
  const value: number = left;
  const label: string = right;
  return `${value} ${label}`;
}

await load();
console.log(getReady());
const pending = start();
console.log(getStarted());
await pending;
await Promise.all([loadLeft(), loadRight()]);
console.log(getBoth());
