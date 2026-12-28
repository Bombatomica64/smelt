export async function limited(tag: string): Promise<string> {
  await new Promise<void>((resolve) => { setTimeout(resolve, 10); });
  console.log(tag, "is cancelled");
  return `${tag} timed out during CancelledError()`;
}
export async function both(left: number, right: number): Promise<number> {
  await Promise.resolve();
  return left / 2 + right / 2;
}
export async function failing(tag: string): Promise<string> {
  await Promise.resolve();
  throw new Error(tag);
}
