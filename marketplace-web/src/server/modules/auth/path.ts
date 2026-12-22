/** A page of this site to return to after signing in; anything else becomes the start page. */
export function localPath(to: string | null | undefined): string {
  return to && /^\/(?![/\\])[^\\\s]*$/.test(to) ? to : '/';
}
