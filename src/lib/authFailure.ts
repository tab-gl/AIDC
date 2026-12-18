/**
 * The backend fails closed: every `/auth/callback` problem (provider error, state mismatch,
 * expired transaction cookie, unprovisioned account) redirects to `/?auth=failed` and logs
 * the detail server-side. The console only learns that the attempt failed, so the landing
 * page shows one honest banner instead of dropping the user back on a silent page.
 */

const PARAM = "auth";
const VALUE = "failed";

/** True when the current URL is the backend's sign-in failure landing. */
export function hasAuthFailure(search: string = window.location.search): boolean {
  return new URLSearchParams(search).get(PARAM) === VALUE;
}

/**
 * Reads and clears the failure marker in one step, so a refresh (or a shared link) cannot
 * keep the banner on screen forever. Returns the marker that was present.
 */
export function consumeAuthFailure(): boolean {
  if (typeof window === "undefined" || !hasAuthFailure()) return false;
  const url = new URL(window.location.href);
  url.searchParams.delete(PARAM);
  window.history.replaceState(null, "", `${url.pathname}${url.search}${url.hash}`);
  return true;
}

export const AUTH_FAILURE_MESSAGE =
  "Ace ID could not complete the sign-in. Your session was not created — try again, and if it keeps failing check the backend logs for the callback error.";
