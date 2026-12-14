// Type declarations for scripts compiled by typebash.
// Copy this file next to your scripts so editors and tsc know the module.

type Arg = string | number | boolean | string[] | number[];

declare module "typebash" {
    /**
     * Runs a shell command. Literal text is shell syntax (pipes, redirects);
     * every `${value}` is passed as one quoted argument, and an array as one
     * argument per element. A failing command stops the script.
     *
     * As a value, returns the command's stdout without trailing newlines.
     */
    export function $(strings: TemplateStringsArray, ...values: Arg[]): string;

    /** Runs a shell command and returns whether it exited with status 0. */
    export function ok(strings: TemplateStringsArray, ...values: Arg[]): boolean;

    export const env: {
        /** The variable's value. The script stops with an error if it is unset or empty. */
        require(name: string): string;
        /** The variable's value, or `fallback` (default "") if it is unset. */
        get(name: string, fallback?: string): string;
    };
}
