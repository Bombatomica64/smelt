export async function later(tag: string, ms: number): Promise<string> {
  await new Promise<void>((resolve) => { setTimeout(resolve, ms); });
  return tag;
}
export async function failing(tag: string): Promise<string> {
  await Promise.resolve();
  throw new Error(tag);
}
