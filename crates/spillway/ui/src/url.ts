/** A URL comes from an environment: only a web address becomes a link. */
export function webLink(url: string): string | null {
  return /^https?:\/\//i.test(url) ? url : null;
}
