interface Settings { name: string; retries: number; tags: string[] }
declare var settings: Settings;
declare var total: number;
declare function announce(text: string): string;
