function g(): void { const xs: number[] = []; class P { toString(): string { xs.push(1); return 'p'; } } const p = new P(); console.log(String(p), xs.length); } g();
