import "./setup.ts";
declare function isEmptyish(value: unknown): boolean;
declare let limit: number;
export const result = [isEmptyish(""), isEmptyish("a")];
export const twice = { limit: limit * 2, text: `max ${limit}` };
export const most = limit;
export const highest = peak;
