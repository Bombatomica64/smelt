function g(): void { const xs: unknown[] = []; class P { k = 1; m(): string { xs.push('a'); return 'p'; } } console.log(new P().m(), xs.length); } g();
