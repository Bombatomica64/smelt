let r: Record<string, number> = {}; function f(): void { r['c'] = 1; } f(); r['a'] = (r['a'] ?? 0) + 1; function g(): void { r['a'] = (r['a'] ?? 0) + 1; } g(); console.log(JSON.stringify(r));
