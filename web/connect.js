// Connect a TV hub: Quick Connect keypad, guided app passwords, passkey invites, devices and sessions.
import { $, api, message } from "./api.js";
import { h, icon } from "./ui.js";
import { qrSvg } from "./qr.js";

let data = { User: { Policy: {} }, Users: [], Devices: [] };
const admin = () => !!data.User.Policy?.IsAdministrator;
const initial = (name) => (name || "?").trim().slice(0, 1).toUpperCase();

export async function connectData() {
  return api("/account");
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const t = h("textarea", { readonly: "", class: "sr", "aria-hidden": "true" });
    t.value = text;
    document.body.append(t);
    t.select();
    const ok = document.execCommand?.("copy") === true;
    t.remove();
    return ok;
  }
}

// ---- user picker: an administrator acts for another user ----
// Up to MANY users: one-tap chips from /account. More: a selected pill and a search box over /account/users.
export const MANY = 8;
export const usersTotal = (d = data) => d.UsersTotal ?? d.Users.length;
const many = () => usersTotal() > MANY;
export const roleText = (u) =>
  u.Policy?.IsAdministrator ? "Admin" : u.Policy?.MaxParentalRatingScore != null ? "Rating limit " + u.Policy.MaxParentalRatingScore : "Standard";
const adminOnly = () => h("span", { class: "badge admin-only", data: { ui: "admin-only" }, text: "Admin" });
const count = (n) => n.toLocaleString();
const whoText = (u) => (u.Id === data.User.Id ? "You · " + u.Name : u.Name);
// Calls `run` 150 ms after the last change; a slower, older response never overwrites a newer one.
function debounced(run, wait = 150) {
  let timer, seq = 0;
  return (...args) => {
    clearTimeout(timer);
    const mine = ++seq;
    return new Promise((resolve) => {
      timer = setTimeout(async () => {
        try {
          const out = await run(...args);
          if (mine === seq) resolve({ out });
        } catch (err) {
          if (mine === seq) resolve({ err });
        }
      }, wait);
    });
  };
}
let pickers = 0;
// `chip(user, selected, pick)` draws one chip in small mode. `selected` may be null (nobody yet).
function userPicker({ label, selected, onPick, chip }) {
  let user = selected;
  const pick = (u) => {
    user = u;
    onPick?.(u);
  };
  if (!many()) {
    const group = h("div", { class: "chips", role: "radiogroup", "aria-label": label, data: { group: "h" } });
    const choose = (u) => {
      pick(u);
      for (const b of group.querySelectorAll("[aria-pressed]")) b.setAttribute("aria-pressed", b.dataset.user === u.Id);
    };
    group.append(
      ...data.Users.map((u) => {
        const c = chip(u, u.Id === user?.Id, () => choose(u));
        c.dataset.user = u.Id;
        return c;
      }),
    );
    return { el: group, get user() { return user; } };
  }
  const n = ++pickers;
  const list = h("ul", { class: "user-options", id: "userOptions" + n, role: "listbox", "aria-label": label, hidden: true });
  const foot = h("p", { class: "user-foot", data: { ui: "user-picker-foot" }, "aria-live": "polite" });
  const input = h("input", {
    type: "search",
    role: "combobox",
    class: "user-search",
    data: { ui: "user-search" },
    "aria-label": label,
    "aria-expanded": "false",
    "aria-autocomplete": "list",
    "aria-controls": list.id,
    autocomplete: "off",
    spellcheck: "false",
    placeholder: "Search " + count(usersTotal()) + " users…",
  });
  const pill = h("span", { class: "user-pill", data: { ui: "user-pill" } });
  const pop = h("div", { class: "user-pop", hidden: true }, list, foot);
  const el = h("div", { class: "user-picker", data: { ui: "user-picker" } }, pill, h("div", { class: "user-field" }, icon("search"), input), pop);
  let items = [],
    active = -1;
  const paintPill = () =>
    pill.replaceChildren(
      icon("user"),
      h("span", { text: user ? whoText(user) : "Nobody selected" }),
      user ? h("small", { text: roleText(user) }) : null,
    );
  const setOpen = (open) => {
    pop.hidden = !open;
    input.setAttribute("aria-expanded", open);
    if (!open) input.removeAttribute("aria-activedescendant");
  };
  const highlight = (i) => {
    active = i;
    [...list.children].forEach((li, k) => li.setAttribute("aria-selected", k === i));
    const li = list.children[i];
    if (li) {
      input.setAttribute("aria-activedescendant", li.id);
      li.scrollIntoView({ block: "nearest" });
    } else input.removeAttribute("aria-activedescendant");
  };
  const choose = (u) => {
    pick(u);
    paintPill();
    input.value = "";
    setOpen(false);
  };
  const fetchUsers = debounced((q) => api("/account/users?q=" + encodeURIComponent(q) + "&limit=20"));
  async function search() {
    const q = input.value.trim();
    const { out, err } = await fetchUsers(q);
    if (err) {
      list.replaceChildren();
      foot.textContent = "Couldn't load users.";
      return setOpen(true);
    }
    items = out.Items;
    list.hidden = !items.length;
    list.replaceChildren(
      ...items.map((u, i) =>
        h(
          "li",
          {
            id: list.id + "-" + i,
            role: "option",
            class: "user-option",
            data: { ui: "user-option" },
            "aria-selected": "false",
            onmousedown: (e) => e.preventDefault(),
            onclick: () => choose(u),
          },
          h("span", { class: "dot-initial", "aria-hidden": "true", text: initial(u.Name) }),
          h("span", { class: "user-text" }, h("strong", { text: whoText(u) }), h("small", { text: roleText(u) })),
          u.Id === user?.Id ? icon("check") : null,
        ),
      ),
    );
    foot.textContent = !out.Total
      ? "No users match “" + q + "”."
      : out.Total > items.length
        ? "Showing " + count(items.length) + " of " + count(out.Total) + (q ? " matches — keep typing to narrow" : " users — type to search")
        : count(out.Total) + (out.Total === 1 ? " user" : " users");
    highlight(items.length ? 0 : -1);
    if (document.activeElement === input) setOpen(true);
  }
  input.addEventListener("focus", search);
  // Old options never stay pickable while a new query is in flight.
  input.addEventListener("input", () => {
    items = [];
    list.replaceChildren();
    list.hidden = true;
    highlight(-1);
    foot.textContent = "Searching…";
    search();
  });
  input.addEventListener("blur", () => setOpen(false));
  input.addEventListener("keydown", (e) => {
    const open = !pop.hidden;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) return search();
      if (items.length) highlight((active + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
    } else if (e.key === "Enter") {
      // Enter never submits the surrounding form: a lookup in flight must not approve or mint for the old pick.
      e.preventDefault();
      if (open && items[active]) choose(items[active]);
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
    }
  });
  paintPill();
  return { el, get user() { return user; } };
}

// ---- relative time ----
function ago(iso) {
  const s = (Date.now() - Date.parse(iso)) / 1000;
  if (!(s >= 0)) return "just now";
  if (s < 45) return "just now";
  if (s < 3600) return Math.max(1, Math.round(s / 60)) + " min ago";
  if (s < 86400) return Math.round(s / 3600) + " h ago";
  return Math.round(s / 86400) + " d ago";
}
const minutes = (iso) => Math.max(0, Math.round((Date.parse(iso) - Date.now()) / 60000));

// ---- Quick Connect: enter -> preview -> connected ----
// An app's sign-in sheet opens `#/connect?code=123456&return=corrosion`. The code only fills the keypad and
// loads the preview: a link can carry someone else's code, so approving always takes a tap. After an
// approval, `return=corrosion` sends the browser to one fixed URL that closes the app's sheet.
const APP_RETURN = "corrosion://connected";
let backToApp = false;
const cells = [...document.querySelectorAll('[data-ui="qc-digit"]')];
const mirror = $("code");
const submit = $("pairSubmit");
const ui = {
  keypad: document.querySelector('[data-ui="qc-keypad"]'),
  hint: $("qcHint"),
  intro: $("qcIntro"),
  device: document.querySelector('[data-ui="qc-device"]'),
  profile: document.querySelector('[data-ui="qc-profile"]'),
  label: $("pairLabel"),
  confirm: document.querySelector('[data-ui="qc-confirm"]'),
  reset: $("qcReset"),
  done: document.querySelector('[data-ui="qc-done"]'),
};
let mode = "enter",
  busy = false,
  preview = null,
  qcPicker = null;
const value = () => cells.map((c) => c.value).join("");

function paint() {
  mirror.value = value();
  const entering = mode === "enter";
  submit.disabled = busy || (entering && value().length !== 6) || (entering && ui.keypad.hasAttribute("data-error"));
  submit.toggleAttribute("aria-busy", busy);
  ui.label.hidden = !entering;
  ui.confirm.hidden = entering;
  ui.keypad.hidden = ui.hint.hidden = ui.intro.hidden = mode !== "enter";
  ui.device.hidden = mode !== "preview";
  ui.reset.hidden = mode !== "preview";
  ui.profile.hidden = mode !== "preview" || !admin();
  submit.hidden = mode === "done";
  ui.done.hidden = mode !== "done";
}
function fail(text) {
  ui.keypad.setAttribute("data-error", "");
  ui.hint.textContent = text;
  ui.hint.dataset.error = "";
  cells[0].focus();
  paint();
}
function clean() {
  ui.keypad.removeAttribute("data-error");
  ui.hint.textContent = "";
  delete ui.hint.dataset.error;
}
export function resetQuickConnect() {
  mode = "enter";
  busy = false;
  preview = null;
  cells.forEach((c) => (c.value = ""));
  clean();
  paint();
}
function fill(text, from = 0) {
  const digits = text.replace(/\D/g, "").slice(0, 6 - from);
  digits.split("").forEach((d, i) => (cells[from + i].value = d));
  changed();
  const next = cells.find((c) => !c.value);
  (next || cells[5]).focus();
}
function changed() {
  if (mode !== "enter") return;
  clean();
  paint();
  if (value().length === 6) lookup();
}
async function lookup() {
  const code = value();
  busy = true;
  paint();
  try {
    const tv = await api("/account/quickconnect/" + code);
    if (value() !== code) return;
    if (Date.parse(tv.ExpiresAt) <= Date.now()) throw Object.assign(Error("expired"), { status: 404 });
    busy = false;
    show(tv);
  } catch (err) {
    if (value() !== code) return;
    busy = false;
    fail(
      err.status === 429
        ? "Too many attempts. Try again in one minute."
        : err.status === 404
          ? "That code has expired. Ask the TV for a new one."
          : err.message,
    );
  } finally {
    busy = false;
    paint();
  }
}
function show(tv) {
  mode = "preview";
  preview = tv;
  const left = minutes(tv.ExpiresAt);
  ui.device.replaceChildren(
    h("span", { class: "glyph" }, icon("tv")),
    h(
      "div",
      {},
      h("strong", { text: tv.DeviceName || "TV" }),
      h("span", { text: [tv.AppName, tv.AppVersion].filter(Boolean).join(" · ") }),
      h("small", { text: left > 0 ? "Code expires in " + left + " min" : "Code expires in under a minute" }),
    ),
  );
  qcPicker = null;
  if (admin()) {
    qcPicker = userPicker({
      label: "Sign in as",
      selected: data.User,
      chip: (u, on, pick) =>
        h(
          "label",
          { class: "chip", data: { ui: "qc-profile-option" } },
          h("input", { type: "radio", name: "qcProfile", value: u.Id, class: "sr", checked: on, onchange: pick }),
          icon("user"),
          u.Name,
        ),
    });
    ui.profile.replaceChildren(
      h("div", { class: "picker-head" }, h("span", { class: "qc-profile-label", text: "Sign in as" }), adminOnly()),
      h("p", { class: "admin-note", text: "Choose which account this TV signs in to." }),
      qcPicker.el,
    );
  }
  paint();
  submit.focus({ preventScroll: true });
}
async function approve() {
  busy = true;
  paint();
  try {
    if (Date.parse(preview.ExpiresAt) <= Date.now()) throw Object.assign(Error("expired"), { status: 404 });
    const user = (admin() && qcPicker?.user) || data.User;
    const picked = admin() ? user.Id : undefined;
    await api("/QuickConnect/Authorize", "POST", { code: preview.Code, user_id: picked });
    message("TV approved.");
    mode = "done";
    ui.done.replaceChildren(
      h("span", { class: "check" }, icon("check")),
      h("h3", { text: "Connected" }),
      h("p", { text: "You can put your phone away. The TV is signing in as " + user.Name + "." }),
      h("button", { type: "button", class: "btn glass fx", onclick: () => (resetQuickConnect(), cells[0].focus()) }, icon("plus"), "Connect another TV"),
    );
    busy = false;
    paint();
    ui.done.scrollIntoView({ block: "nearest" });
    if (backToApp) {
      backToApp = false;
      ui.done.append(h("a", { class: "btn primary fx", href: APP_RETURN, data: { ui: "qc-return" } }, icon("back"), "Back to the app"));
      location.assign(APP_RETURN);
    }
  } catch (err) {
    busy = false;
    mode = "enter";
    preview = null;
    cells.forEach((c) => (c.value = ""));
    paint();
    fail(
      err.status === 429
        ? "Too many attempts. Try again in one minute."
        : err.status === 404
          ? "That code has expired. Ask the TV for a new one."
          : err.message,
    );
  }
}
cells.forEach((cell, i) => {
  // A tap on any empty cell starts at the first empty one, so the row is one touch target.
  cell.addEventListener("focus", () => {
    const first = cells.find((c) => !c.value);
    if (!cell.value && first !== cell) return first.focus();
    cell.select();
  });
  cell.addEventListener("click", () => document.activeElement === cell && cell.select());
  cell.addEventListener("input", () => {
    const digits = cell.value.replace(/\D/g, "");
    if (digits.length > 1) return fill(digits, i);
    cell.value = digits;
    if (digits && i < 5) cells[i + 1].focus();
    changed();
  });
  cell.addEventListener("keydown", (e) => {
    if (e.key === "Backspace" && !cell.value && i > 0) {
      e.preventDefault();
      cells[i - 1].value = "";
      cells[i - 1].focus();
      changed();
    } else if (e.key === "ArrowLeft" && i > 0) (e.preventDefault(), cells[i - 1].focus());
    else if (e.key === "ArrowRight" && i < 5) (e.preventDefault(), cells[i + 1].focus());
  });
  cell.addEventListener("paste", (e) => {
    e.preventDefault();
    const text = e.clipboardData?.getData("text") || "";
    if (text.replace(/\D/g, "").length >= 6) fill(text, 0);
    else fill(text, i);
  });
});
// The mirror keeps `input#code` usable for password managers, the browser test and assistive tech.
mirror.addEventListener("input", () => {
  const typed = mirror.value;
  resetQuickConnect();
  fill(typed, 0);
});
ui.reset.addEventListener("click", () => (resetQuickConnect(), cells[0].focus()));
$("pair").addEventListener("submit", (e) => {
  e.preventDefault();
  if (busy) return;
  if (mode === "preview") approve();
  else if (mode === "enter" && value().length === 6) lookup();
});

// ---- Server chip: tap to copy the address the TV needs ----
$("hostText").textContent = "Server · " + location.host;
const hostChip = document.querySelector('[data-ui="connect-host"]');
hostChip.addEventListener("click", async () => {
  if (!(await copyText(location.origin))) return message("Select the address and copy it.");
  $("hostText").textContent = "Copied";
  setTimeout(() => ($("hostText").textContent = "Server · " + location.host), 1500);
});

// ---- App Password pane: name -> details ----
const APPS = ["Channels", "Neptune", "TellyFlip", "Peloton"];
let poll, pending;
const label = () => $("label");
function paintPresets() {
  $("presets").replaceChildren(
    ...APPS.map((name) =>
      h(
        "button",
        {
          type: "button",
          class: "chip fx",
          data: { ui: "device-preset" },
          onclick: () => {
            label().value = name;
            label().focus();
            label().setSelectionRange(name.length, name.length);
          },
        },
        icon("grid"),
        name,
      ),
    ),
  );
}

function copyRow(name, value, id) {
  const val = h("output", { data: { ui: "copy-value" }, id: id || null, text: value });
  const btn = h("button", { type: "button", class: "btn glass fx small copy", data: { ui: "copy" }, "aria-label": "Copy " + name }, icon("copy"), "Copy");
  btn.addEventListener("click", async () => {
    if (!(await copyText(val.textContent))) return message("Select the text and copy it.");
    btn.replaceChildren(icon("check"), "Copied");
    setTimeout(() => btn.isConnected && btn.replaceChildren(icon("copy"), "Copy"), 1500);
  });
  return h("div", { class: "copy-field" + (name === "Server URL" ? " url" : ""), data: { ui: "copy-field" } }, h("span", { class: "k", text: name }), val, btn);
}
// The device list alone: polling never re-sends the user list.
async function refreshDevices() {
  const devices = await api(admin() ? "/account/devices?all=1" : "/account/devices");
  data.Devices = devices;
  renderDevices(devices);
  return devices;
}
function stopPolling() {
  clearInterval(poll);
  clearTimeout(pending);
  poll = pending = null;
}
// Back to the name step; the password leaves the DOM.
function resetApp() {
  stopPolling();
  $("creds").replaceChildren();
  $("creds").hidden = true;
  $("appName").hidden = false;
  label().value = "";
}
function creds(pw) {
  stopPolling();
  const started = Date.now();
  const badge = h("p", { class: "status", data: { ui: "connect-status", state: "waiting" } }, h("i", { class: "pulse" }), h("span", { text: "Waiting for device…" }));
  const box = $("creds");
  box.replaceChildren(
    h("p", { class: "pane-help", text: "In your app, sign in to a Jellyfin server with these details." }),
    copyRow("Server URL", location.origin),
    copyRow("Username", pw.username || data.User.Name),
    copyRow("App Password", pw.Password, "generated"),
    badge,
    h("button", { type: "button", class: "btn glass fx wide", onclick: resetApp }, icon("check"), "Done"),
  );
  box.hidden = false;
  $("appName").hidden = true;
  const tick = async () => {
    if ($("connect").hidden || box.hidden) return stopPolling();
    try {
      const devices = await refreshDevices();
      const me = devices.find((d) => d.id === pw.id);
      if (!me) return stopPolling();
      if (me.connected) {
        stopPolling();
        badge.dataset.state = "connected";
        badge.replaceChildren(h("i", { class: "ok" }), h("span", { text: "Connected · " + me.device_label }));
        // The one-time password leaves the page as soon as the app has used it.
        $("generated").textContent = "Used";
        $("generated").dataset.used = "";
        $("generated").closest(".copy-field").querySelector("button")?.remove();
      } else if (Date.now() - started > 60000)
        badge.querySelector("span").textContent = "Still waiting? Check that the Server URL matches on the TV.";
    } catch {
      /* keep waiting */
    }
  };
  poll = setInterval(tick, 3000);
  // Safety ceiling: the one-time password never stays in the page for more than five minutes.
  pending = setTimeout(() => {
    if ($("generated")?.isConnected && badge.dataset.state !== "connected") {
      stopPolling();
      $("generated").textContent = "Expired";
      $("generated").closest(".copy-field").querySelector("button")?.remove();
    }
  }, 300000);
}
$("password").addEventListener("submit", async (e) => {
  e.preventDefault();
  message("");
  try {
    const pw = await api("/account/passwords", "POST", { Label: label().value, UserId: $("owner").value || data.User.Id });
    creds(pw);
    await refreshDevices();
  } catch (err) {
    message(err.message, true);
  }
});

// ---- Passkey invite sheet (administrators) ----
let sheet;
function closeSheet() {
  if (!sheet) return;
  const { root, opener, onKey, close } = sheet;
  close();
  document.removeEventListener("keydown", onKey, true);
  root.remove();
  $("app").inert = false;
  sheet = null;
  if (opener?.isConnected) opener.focus({ preventScroll: true });
}
let opening = false;
export async function openInvite(opener, preselect = null) {
  // One invite at a time: ignore taps while the sheet is open or an invite is being created.
  if (sheet || opening) return;
  opening = true;
  try {
    await mountInvite(opener, preselect);
  } finally {
    opening = false;
  }
}
async function mountInvite(opener, preselect = null) {
  // Many users: nobody is preselected and no invite exists until the admin picks someone.
  const others = data.Users.filter((u) => u.Id !== data.User.Id);
  let target = preselect || (many() ? null : others[0] || data.User),
    current = null;
  const title = h("h2", { id: "inviteTitle", text: "Invite a user" });
  const tile = h("div", { class: "qr-tile", data: { ui: "invite-qr" } });
  const link = h("p", { class: "invite-link", data: { ui: "invite-link" } });
  const foot = h("p", { class: "invite-foot" });
  const copy = h("button", { type: "button", class: "btn primary fx", data: { ui: "invite-copy" } }, icon("copy"), "Copy link");
  const share = h("button", { type: "button", class: "btn glass fx", data: { ui: "invite-share" } }, icon("share"), "Share…");
  const cancel = h("button", { type: "button", class: "btn glass fx small" }, icon("x"), "Cancel invite");
  const picker = userPicker({
    label: "Invite for",
    selected: target,
    onPick: (u) => ((target = u), make()),
    chip: (u, on, pick) => h("button", { type: "button", class: "chip fx", "aria-pressed": on, onclick: pick }, icon("user"), u.Name),
  });
  const note = h("p", { class: "admin-note", text: "Send this one-time link so they can create a passkey and sign in." });
  const body = h(
    "div",
    { class: "sheet-body" },
    adminOnly(),
    title,
    note,
    picker.el,
    tile,
    link,
    h("div", { class: "invite-actions" }, copy, share),
    foot,
    cancel,
  );
  const scrim = h("div", { class: "scrim" });
  const root = h("div", { class: "sheet-layer" }, scrim, h("section", { class: "sheet-bottom glass", data: { ui: "invite" }, role: "dialog", "aria-modal": "true", "aria-labelledby": "inviteTitle" }, body));
  const url = () => location.origin + "/#invite=" + current.token;
  const revoke = () => current && api("/account/invites/" + current.id, "DELETE").catch(() => {});
  let closed = false;
  async function make() {
    tile.classList.add("loading");
    const old = current;
    current = null;
    if (old) api("/account/invites/" + old.id, "DELETE").catch(() => {});
    title.textContent = "Invite " + target.Name;
    copy.disabled = share.disabled = true;
    const asked = target;
    try {
      const made = await api("/account/invites", "POST", { user_id: asked.Id });
      // A newer pick replaced this one, or the sheet closed, while it was being created.
      if (closed || asked !== target) return api("/account/invites/" + made.id, "DELETE").catch(() => {});
      current = made;
      copy.disabled = share.disabled = false;
      tile.replaceChildren(qrSvg(url()));
      tile.classList.remove("loading");
      link.textContent = location.host + "/#invite=" + made.token.slice(0, 5) + "…" + made.token.slice(-4);
      const at = new Date(made.expires_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
      foot.textContent = "Single-use link · expires in 24 hours (" + at + ")";
    } catch (err) {
      closeSheet();
      message(err.message, true);
    }
  }
  copy.addEventListener("click", async () => {
    if (!(await copyText(url()))) return message("Select the link and copy it.");
    copy.replaceChildren(icon("check"), "Copied");
    setTimeout(() => copy.isConnected && copy.replaceChildren(icon("copy"), "Copy link"), 1500);
  });
  share.addEventListener("click", () => {
    const text = "You're invited to Corrosion. Open this link to set up your passkey: " + url();
    if (navigator.share) navigator.share({ title: "Corrosion invite", text, url: url() }).catch(() => {});
    else location.href = "mailto:?subject=" + encodeURIComponent("Corrosion invite") + "&body=" + encodeURIComponent(text);
  });
  cancel.addEventListener("click", async () => {
    await revoke();
    current = null;
    closeSheet();
    message("Invite cancelled.");
  });
  scrim.addEventListener("click", closeSheet);
  const onKey = (e) => {
    // An open user list takes Escape first.
    if (e.key === "Escape" && e.target.getAttribute?.("aria-expanded") === "true") return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeSheet();
    } else if (e.key === "Tab") {
      const items = [...root.querySelectorAll("button:not([disabled]), input")];
      const first = items[0],
        last = items.at(-1);
      if (e.shiftKey && document.activeElement === first) (e.preventDefault(), last.focus());
      else if (!e.shiftKey && document.activeElement === last) (e.preventDefault(), first.focus());
    }
  };
  if (target) {
    await make();
    if (!current) return;
  } else {
    copy.disabled = share.disabled = true;
    tile.replaceChildren(h("span", { class: "qr-empty", text: "Choose a user to create an invite link." }));
    link.textContent = "";
    foot.textContent = "Search " + count(usersTotal()) + " users to create a single-use invite link.";
  }
  // Listen only once the sheet is mounted, so a failed creation cannot leak the key handler.
  document.addEventListener("keydown", onKey, true);
  document.body.append(root);
  $("app").inert = true;
  sheet = { root, opener, onKey, close: () => (closed = true) };
  (target ? copy : picker.el.querySelector("input") || copy).focus({ preventScroll: true });
}
export function closeInvite() {
  closeSheet();
}
document.querySelector('[data-ui="invite-open"]').addEventListener("click", (e) => openInvite(e.currentTarget).catch((err) => message(err.message, true)));

// ---- Devices & sessions ----
const KIND = { passkey_web: "Passkey", passkey_native: "Passkey", oidc_web: "Single sign-on", quick_connect: "Quick Connect", app_password: "App password", api_key: "Administrator key", legacy: "Session" };
const GLYPH = { passkey_web: "globe", passkey_native: "phone", oidc_web: "globe", api_key: "globe", quick_connect: "tv", app_password: "tv", legacy: "globe" };
function model(devices) {
  const sessions = devices.filter((d) => !d.App);
  const apps = devices.filter((d) => d.App);
  const linked = new Map(apps.map((a) => [a.id, []]));
  const rest = [];
  for (const s of sessions) (linked.get(s.app_password_id) || rest).push(s);
  const last = (...xs) => xs.filter(Boolean).sort().at(-1) || null;
  const rows = apps.map((a) => {
    const live = linked.get(a.id);
    const playing = live.map((s) => s.now_playing).find(Boolean);
    return {
      id: a.id,
      title: a.device_label || a.app_name || "App",
      kind: "app_password",
      user: a.username,
      client: live.map((s) => s.app_name).find((n) => n && n !== "Jellyfin"),
      active: last(a.last_used_at, ...live.map((s) => s.last_used_at)),
      created: a.created_at,
      playing,
      connected: a.connected,
      compat: a.compat || {},
    };
  });
  for (const s of rest) {
    const web = s.kind === "passkey_web" || s.kind === "oidc_web" || s.kind === "api_key";
    rows.push({
      id: s.id,
      title: s.device_name || s.app_name || "Device",
      kind: s.kind,
      user: s.username,
      client: web ? null : s.app_name,
      active: s.last_used_at,
      created: s.created_at,
      playing: s.now_playing,
      connected: true,
      compat: s.compat || {},
    });
  }
  return rows.sort((a, b) => !!b.playing - !!a.playing || Date.parse(b.active || b.created || 0) - Date.parse(a.active || a.created || 0));
}
export function renderDevices(devices) {
  const box = $("devices");
  const rows = model(devices);
  document.querySelector('[data-ui="devices-count"]').textContent = rows.length;
  if (!rows.length) return box.replaceChildren(h("p", { class: "empty", data: { ui: "empty" }, text: "Nothing is connected yet." }));
  box.replaceChildren(
    ...rows.map((r) => {
      const activity = r.playing
        ? "Playing now · " + r.playing
        : r.connected
          ? "Last active " + (r.active ? ago(r.active) : "never")
          : "Not connected yet · added " + ago(r.created);
      const h264On = !!r.compat?.h264_only;
      const compatBtn = h(
        "button",
        {
          type: "button",
          class: "btn glass fx small",
          data: { ui: "device-compat" },
          "aria-pressed": h264On,
          "aria-description": (h264On ? "Disable" : "Force") + " H.264 fallback for " + r.title,
        },
        icon("layers"),
        h264On ? "H.264 only" : "Auto format",
      );
      compatBtn.addEventListener("click", async () => {
        compatBtn.disabled = true;
        try {
          await api("/account/devices/" + r.id, "POST", { h264_only: !h264On });
          message(
            (!h264On ? "Forced H.264 fallback for " : "Restored automatic format selection for ") +
              r.title +
              ".",
          );
          await refreshDevices();
        } catch (err) {
          compatBtn.disabled = false;
          message(err.message, true);
        }
      });
      const revoke = h("button", { type: "button", class: "btn glass fx small", data: { ui: "revoke" }, "aria-label": "Revoke " + r.title }, icon("ban"), "Revoke");
      revoke.addEventListener("click", async () => {
        revoke.disabled = true;
        try {
          await api("/account/devices/" + r.id, "DELETE");
          message("Revoked. " + r.title + " will ask to sign in again.");
          await refreshDevices();
        } catch (err) {
          revoke.disabled = false;
          message(err.message, true);
        }
      });
      return h(
        "article",
        { class: "device row", data: { ui: "device-card" } },
        h("span", { class: "glyph", "aria-hidden": "true" }, icon(GLYPH[r.kind] || "globe")),
        h(
          "div",
          { class: "device-text" },
          h("strong", { text: r.title }),
          h(
            "span",
            { class: "who-line" },
            h("i", { class: "dot-initial", text: initial(r.user), "aria-hidden": "true" }),
            h("span", { text: [r.user, activity].join(" · ") }),
          ),
          h(
            "span",
            { class: "badges" },
            h("span", { class: "badge", text: KIND[r.kind] || "Session" }),
            h264On ? h("span", { class: "badge", text: "H.264 fallback" }) : null,
            r.client ? h("small", { text: r.client }) : null,
            r.created ? h("small", { text: "since " + new Date(r.created).toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }) }) : null,
          ),
        ),
        h("span", { class: "playing-dot", hidden: !r.playing }),
        h("div", { class: "device-actions" }, compatBtn, revoke),
      );
    }),
  );
}

// ---- the hub ----
// Segmented control: one pane at a time, a 180 ms crossfade, the thumb slides under the selected tab.
const tabs = [...document.querySelectorAll('[data-ui="connect-mode-option"]')];
const panes = { code: $("paneCode"), password: $("panePassword") };
function setMode(mode, focus = false) {
  tabs.forEach((t) => {
    const on = t.dataset.mode === mode;
    t.setAttribute("aria-selected", on);
    t.tabIndex = on ? 0 : -1;
    if (on && focus) t.focus();
  });
  document.querySelector('[data-ui="connect-mode"]').dataset.mode = mode;
  for (const [k, pane] of Object.entries(panes)) {
    const show = k === mode;
    if (pane.hidden === !show) continue;
    pane.hidden = !show;
    if (show) pane.classList.add("fade-in");
  }
}
for (const pane of Object.values(panes)) pane.addEventListener("animationend", () => pane.classList.remove("fade-in"));
tabs.forEach((t, i) => {
  t.addEventListener("click", () => setMode(t.dataset.mode));
  t.addEventListener("keydown", (e) => {
    if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
      e.preventDefault();
      setMode(tabs[(i + 1) % tabs.length].dataset.mode, true);
    }
  });
});

const devicesRow = document.querySelector('[data-ui="devices-open"]');
devicesRow.addEventListener("click", () => {
  const open = devicesRow.getAttribute("aria-expanded") !== "true";
  devicesRow.setAttribute("aria-expanded", open);
  $("devices").hidden = !open;
  if (open) $("devices").classList.add("fade-in");
});
$("devices").addEventListener("animationend", () => $("devices").classList.remove("fade-in"));

export function setConnectData(d) {
  data = d;
}
export function mountQuickConnect(slot, d) {
  data = d;
  if ($("qcCard").parentElement !== slot) slot.append($("qcCard"));
  resetQuickConnect();
}
export function renderConnect(d) {
  stopPolling();
  closeSheet();
  mountQuickConnect($("hubQc"), d);
  setMode("code");
  resetApp();
  const owner = $("owner");
  $("ownerRow").hidden = !admin();
  owner.replaceChildren(...d.Users.map((u) => new Option(u.Name, u.Id, false, u.Id === d.User.Id)));
  owner.value = d.User.Id;
  // Many users: the search picker drives the hidden select, so the form still sends its value.
  owner.hidden = admin() && many();
  $("ownerPicker").replaceChildren();
  if (admin() && many())
    $("ownerPicker").append(
      userPicker({
        label: "Account",
        selected: d.User,
        onPick: (u) => owner.replaceChildren(new Option(u.Name, u.Id, true, true)),
      }).el,
    );
  devicesRow.setAttribute("aria-expanded", "false");
  $("devices").hidden = true;
  renderDevices(d.Devices);
}
export function connectLink(params) {
  backToApp = params.get("return") === "corrosion";
  const code = params.get("code") ?? "";
  setMode("code");
  resetQuickConnect();
  if (!/^\d{6}$/.test(code)) return;
  // As if typed, without focusing a cell: the phone keyboard stays down for the preview.
  cells.forEach((c, i) => (c.value = code[i]));
  changed();
}
export function leaveConnect() {
  backToApp = false;
  stopPolling();
  closeSheet();
}
paintPresets();
paint();
