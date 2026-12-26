type Handler = (value: number) => void;
function each(values: number[], handler: Handler): void {
  for (const value of values) handler(value);
}
class Bus {
  private handlers: Handler[] = [];
  on(handler: Handler): void {
    this.handlers.push(handler);
  }
  emit(value: number): void {
    for (const handler of this.handlers) handler(value);
  }
}
const log: string[] = [];
const slow = async (value: number): Promise<string> => {
  log.push(`start ${value}`);
  await null;
  log.push(`end ${value}`);
  return `v${value}`;
};
each([1, 2], slow);
log.push("after each");
const bus = new Bus();
bus.on(slow);
bus.on(async (value) => {
  log.push(`inline ${value}`);
});
bus.emit(3);
log.push("after emit");
setTimeout(() => {
  console.log(log.join("\n"));
}, 0);
