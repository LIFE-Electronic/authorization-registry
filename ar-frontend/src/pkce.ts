const pendingKey = "pending-pkce";
const callback = () => window.location.origin + "/callback";

function encode(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

export async function beginLogin(): Promise<URLSearchParams> {
  const verifier = encode(crypto.getRandomValues(new Uint8Array(32)));
  const state = encode(crypto.getRandomValues(new Uint8Array(32)));
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(verifier),
  );
  const { pathname, search, hash } = window.location;
  const path = pathname + search + hash;
  sessionStorage.setItem(pendingKey, JSON.stringify({ verifier, state, path }));
  return new URLSearchParams({
    redirect_uri: callback(),
    state,
    code_challenge_method: "S256",
    code_challenge: encode(new Uint8Array(digest)),
  });
}

export function cancelLogin() {
  sessionStorage.removeItem(pendingKey);
}

export async function exchangeLogin(api: string, code: string, state: string) {
  const pending = JSON.parse(sessionStorage.getItem(pendingKey) ?? "null");
  if (!code || !state || pending?.state !== state || !pending.verifier) {
    throw new Error("Login state mismatch. Start a new login.");
  }
  cancelLogin();
  const response = await fetch(api + "/connect/human/exchange", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    redirect: "error",
    cache: "no-store",
    body: JSON.stringify({
      code,
      code_verifier: pending.verifier,
      redirect_uri: callback(),
    }),
  });
  if (!response.ok) throw new Error("Login expired. Start a new login.");
  const { access_token: token } = await response.json();
  if (typeof token !== "string" || !token)
    throw new Error("Invalid login response");
  const path: string = pending.path;
  const local =
    path.startsWith("/") && !path.startsWith("//") && !/[\\\r\n\t]/.test(path);
  return { token, to: local ? path : "/" };
}
