// Functions named like the commands a script runs must not replace them.
import { $ } from "typebash";

function echo(s: string): void {
    console.log(`ts ${s}`);
}

function cat(): string {
    return "ts cat";
}

echo("hi");
$`echo shell`;
console.log(cat(), $`printf 'piped' | cat`);
