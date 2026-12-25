export const mixed: unknown[] = [[1], null, 0];
export const inner: unknown[] = [{ n: 1 }];
export const loose: any = { deep: { list: [1] } };
export const nested: Record<string, unknown[]> = { a: [1] };
export function parts() { return [mixed, mixed[0], inner[0], loose.deep, nested.a]; }
export const reader = { mixed: () => mixed, loose: () => loose.deep.list };
