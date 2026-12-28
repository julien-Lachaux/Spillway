const MAX_URL_BYTES = 2048;

/**
 * A URL may come from an environment or a repository: only a plain web address becomes a link. The
 * same rule as `is_web_address` in `spillway-ui-commands/src/open.rs`: `http` or `https`, a host,
 * printable ASCII without quoting characters, and no user part that would hide the host.
 */
export function webLink(url: string): string | null {
  const authority = /^https?:\/\/([^/?#]+)/.exec(url)?.[1];
  const plain = url.length <= MAX_URL_BYTES && /^[!-~]+$/.test(url) && !/["'<>\\^`{|}]/.test(url);
  return authority && plain && !authority.includes("@") ? url : null;
}
