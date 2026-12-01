const EXCLUDED_REQUEST_HEADERS = new Set([
  "connection", "content-length", "host", "keep-alive", "proxy-authenticate",
  "proxy-authorization", "te", "trailer", "transfer-encoding", "upgrade",
  "accept-encoding"
]);

function backendOrigin() {
  const value = String(process.env.AIDC_BACKEND_URL || "").trim();
  if (!value) throw new Error("AIDC_BACKEND_URL is not configured in Vercel.");
  const url = new URL(value);
  if (!["https:", "http:"].includes(url.protocol) || url.username || url.password || url.pathname !== "/" || url.search || url.hash) throw new Error("AIDC_BACKEND_URL must be a bare backend origin.");
  if (process.env.NODE_ENV === "production" && url.protocol !== "https:") throw new Error("AIDC_BACKEND_URL must use HTTPS in production.");
  return url.origin;
}

function serializeBody(req) {
  if (["GET", "HEAD"].includes(String(req.method || "GET").toUpperCase())) return undefined;
  if (req.body === undefined || req.body === null || req.body === "") return undefined;
  if (typeof req.body === "string" || Buffer.isBuffer(req.body)) return req.body;
  if (String(req.headers["content-type"] || "").toLowerCase().includes("application/x-www-form-urlencoded")) return new URLSearchParams(req.body).toString();
  return JSON.stringify(req.body);
}

/**
 * Resolves the upstream pathname + query string from either a Vercel rewrite
 * (`/api/proxy?__proxy_path=analytics/operations&days=30`) or a direct request
 * (`/api/analytics/operations?days=30`). Always strips `__proxy_path` before
 * forwarding and refuses scheme-relative or backslash paths.
 */
export function resolveProxyTarget(rawUrl, base, { auth = false } = {}) {
  const raw = String(rawUrl || "/");
  if (!raw.startsWith("/") || raw.startsWith("//") || raw.includes("\\")) {
    return null;
  }
  const incoming = new URL(raw, "https://console.ace-base.cc");
  if (incoming.origin !== "https://console.ace-base.cc" || !incoming.pathname.startsWith("/") || incoming.pathname.startsWith("//") || incoming.pathname.includes("\\")) {
    return null;
  }

  let pathname;
  const rewrittenPath = incoming.searchParams.get("__proxy_path");
  if (rewrittenPath !== null || incoming.pathname === "/api/proxy" || incoming.pathname === "/api/auth-proxy") {
    const rawSegment = rewrittenPath ?? "";
    if (rawSegment.startsWith("/") || rawSegment.includes("\\") || rawSegment.includes("..")) {
      return null;
    }
    const prefix = auth ? "/auth" : "/api";
    pathname = rawSegment ? `${prefix}/${rawSegment}` : prefix;
  } else {
    pathname = auth ? incoming.pathname.replace(/^\/api\/auth(?=\/|$)/, "/auth") : incoming.pathname;
  }

  if (!pathname.startsWith("/") || pathname.startsWith("//") || pathname.includes("\\")) {
    return null;
  }

  const forwardedParams = new URLSearchParams(incoming.searchParams);
  forwardedParams.delete("__proxy_path");
  const query = forwardedParams.toString();
  const target = new URL(pathname + (query ? `?${query}` : ""), base);
  if (target.origin !== base) return null;
  return target;
}

export async function proxyRequest(req, res, { auth = false } = {}) {
  let base;
  try { base = backendOrigin(); }
  catch (error) { return res.status(503).json({ error: error.message, code: "AIDC_BACKEND_NOT_CONFIGURED" }); }
  try {
    const target = resolveProxyTarget(req.url, base, { auth });
    if (!target) {
      return res.status(400).json({ error: "Invalid request path.", code: "INVALID_PATH" });
    }
    const headers = new Headers();
    for (const [key, value] of Object.entries(req.headers || {})) {
      if (value == null || EXCLUDED_REQUEST_HEADERS.has(key.toLowerCase())) continue;
      headers.set(key, Array.isArray(value) ? value.join(", ") : String(value));
    }
    headers.set("x-forwarded-host", String(req.headers.host || "console.ace-base.cc"));
    headers.set("x-forwarded-proto", "https");
    headers.set("x-forwarded-for", [req.headers["x-forwarded-for"], req.socket?.remoteAddress].filter(Boolean).join(", "));
    const upstream = await fetch(target, {
      method: req.method || "GET",
      headers,
      body: serializeBody(req),
      redirect: "manual",
      signal: AbortSignal.timeout(20_000)
    });
    res.status(upstream.status);
    res.setHeader("cache-control", "no-store");
    for (const [key, value] of upstream.headers) {
      if (["connection", "content-length", "content-encoding", "keep-alive", "transfer-encoding", "set-cookie"].includes(key.toLowerCase())) continue;
      res.setHeader(key, value);
    }
    const cookies = typeof upstream.headers.getSetCookie === "function" ? upstream.headers.getSetCookie() : [];
    if (cookies.length) res.setHeader("set-cookie", cookies);
    return res.send(Buffer.from(await upstream.arrayBuffer()));
  } catch (error) {
    if (error instanceof Error && (error.name === "TimeoutError" || error.name === "AbortError")) {
      return res.status(504).json({ error: "AIDC backend timed out.", code: "AIDC_BACKEND_TIMEOUT" });
    }
    console.error("AIDC backend proxy failed", error instanceof Error ? error.message : "unknown error");
    return res.status(502).json({ error: "AIDC backend is unreachable.", code: "AIDC_BACKEND_UNAVAILABLE" });
  }
}
