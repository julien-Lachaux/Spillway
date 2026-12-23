import axe from "axe-core";

/** What axe can see without a browser; contrast.test.ts checks the colour tokens instead. */
export async function axeViolations(): Promise<string[]> {
  document.documentElement.lang = "fr";
  const result = await axe.run(document, { rules: { "color-contrast": { enabled: false } } });
  return result.violations.map((v) => `${v.id}: ${v.help}`);
}
