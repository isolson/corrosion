const $ = (id) => document.getElementById(id);
let toastTimer;
// Toasts auto-hide after 4 s; errors stay until dismissed (click the toast).
function message(text, error = false) {
  const el = $("message");
  clearTimeout(toastTimer);
  el.textContent = text;
  el.classList.toggle("show", !!text);
  el.dataset.error = error ? "1" : "";
  if (text && !error) toastTimer = setTimeout(() => message(""), 4000);
}
$("message").addEventListener("click", () => message(""));
// A server restart or a proxy without its server: no answer, or a 502, 503 or 504. A later try can clear it.
const transient = (err) => err.status === undefined ? err instanceof TypeError : err.status >= 502 && err.status <= 504;
const RETRY_DELAYS = [500, 1000, 2000];
// `retry`: only for requests that are safe to send twice.
async function api(path, method = "GET", data, headers = {}, signal, retry = method === "GET") {
  for (const wait of retry ? RETRY_DELAYS : []) {
    try {
      return await send(path, method, data, headers, signal);
    } catch (err) {
      if (signal?.aborted || !navigator.onLine || !transient(err)) throw err;
    }
    await new Promise((resolve) => setTimeout(resolve, wait));
    signal?.throwIfAborted();
  }
  return send(path, method, data, headers, signal);
}
async function send(path, method, data, headers, signal) {
  const res = await fetch(path, {
    method,
    headers: {
      "Content-Type": "application/json",
      "X-Emby-Authorization":
        'MediaBrowser Client="Corrosion Web", Version="1.0"',
      ...headers,
    },
    body: JSON.stringify(data),
    priority: "high",
    signal,
  });
  if (!res.ok) {
    const err = Error(
      res.status === 401
        ? "Sign in to continue."
        : "Request failed (" + res.status + ").",
    );
    err.status = res.status;
    throw err;
  }
  return res.status === 204 ? null : res.json();
}
function on(el, action, event = "click") {
  el.addEventListener(event, async (e) => {
    e.preventDefault();
    message("");
    try {
      await action();
    } catch (err) {
      message(err.message, true);
    }
  });
}
// `glyph` is an element from icon(): every button with text carries one.
function button(text, action, className = "btn glass fx", glyph) {
  const el = document.createElement("button");
  el.append(...(glyph ? [glyph, text] : [text]));
  el.className = className;
  on(el, action);
  return el;
}
const session = {};
export { $, api, button, message, on, session, transient };
