import { $ } from "typebash";
import { twice } from "./math.ts";
console.log("text loads");
export const sep = ", ";
export function shout(s: string): string {
  return s.toUpperCase() + "!".repeat(twice(1));
}
export function words(s: string): string[] {
  return s.split(" ");
}
export function host(): string {
  return $`echo local`;
}
