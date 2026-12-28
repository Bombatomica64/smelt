export const seen: string[] = [];
export const log = (s: string) => { seen.push(s); console.log(s); };
