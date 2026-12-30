// A callback that answers a promise hands over the promise, whatever may throw
// in it.
class Waiter {
  constructor(public name: string) {}
  async wait(count: number): Promise<string> {
    if (count > 2) throw new Error(`${this.name} waited`);
    return this.name + count;
  }
}
const one = new Waiter("a");
const two = new Waiter("b");
console.log(await Promise.all([one, two].map((each) => one.wait.call(each, 2))));
const settled = await Promise.allSettled([one, two].map((each) => one.wait.call(each, 3)));
for (const each of settled) console.log(each.status === "rejected" ? each.reason.message : each.value);
export {};
