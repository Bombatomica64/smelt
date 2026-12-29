function attempt<R>(func: () => R): [null, R] | [Error, null] {
  try { return [null, func()]; } catch (e) { return [e as Error, null]; }
}
interface Options { open?: string; close?: string; tools?: object }
export const settings = { open: "<", close: ">", tools: { wrap } };
export function wrap(text: string, options?: Options, guard?: object): string {
  if (guard) { options = settings; }
  options = { ...settings, ...options };
  const [error, made] = attempt(() => `${options!.open}${text}${options!.close}`);
  if (error) throw error;
  return made as string;
}
console.log(wrap("a"), wrap("b", { open: "[" }), wrap("c", { open: "[" }, {}));
