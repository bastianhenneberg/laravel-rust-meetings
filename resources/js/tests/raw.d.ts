// A file's text, as Vite's `?raw` imports it: the tests read the server's messages this way.
declare module '*?raw' {
    const text: string;
    export default text;
}

// Several files' text at once, as Vite's `import.meta.glob` reads them with `?raw`: the tests scan the pages this way.
interface ImportMeta {
    glob(
        patterns: string | string[],
        options: { query: '?raw'; import: 'default'; eager: true },
    ): Record<string, string>;
}
