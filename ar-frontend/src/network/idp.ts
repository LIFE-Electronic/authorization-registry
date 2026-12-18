import { beginLogin, cancelLogin } from "../pkce";
import { baseAPIUrl } from "./fetch";

let starting: Promise<never> | undefined;

export function initLogin() {
  starting ??= startLogin().catch((error) => {
    starting = undefined;
    throw error;
  });
  return starting;
}

async function startLogin(): Promise<never> {
  const loginQuery = await beginLogin();
  const getParamsUrl = `${baseAPIUrl}/connect/human/auth_params?${loginQuery}`;
  const response = await fetch(getParamsUrl);
  if (!response.ok) throw new Error("Cannot start login");
  const params = await response.json();

  const loginUrl = `${baseAPIUrl}/connect/human/auth`;

  const form = document.createElement("form");
  form.setAttribute("method", "POST");
  form.setAttribute("action", loginUrl);

  for (const [key, value] of Object.entries(params)) {
    const hiddenField = document.createElement("input");
    hiddenField.setAttribute("type", "hidden");
    hiddenField.setAttribute("name", key);
    hiddenField.setAttribute("value", value as string);

    form.appendChild(hiddenField);
  }

  document.body.appendChild(form);

  form.submit();
  // Keep the protected route suspended while the browser navigates away.
  return new Promise<never>(() => {});
}

export function initLogout() {
  cancelLogin();
  const redirectUrl = encodeURIComponent(window.location.href);
  const logoutUrl = `${baseAPIUrl}/connect/human/logout?redirect_uri=${redirectUrl}`;
  window.location.href = logoutUrl;
}
