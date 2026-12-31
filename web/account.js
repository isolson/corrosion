import { $, api, button, message, on } from "./api.js";
import { errorState, h, icon } from "./ui.js";
import { stop } from "./player.js";
import { pref, setPref } from "./prefs.js";
import { MANY, mountQuickConnect, openInvite, roleText, setConnectData, usersTotal } from "./connect.js";

// WebAuthn registration for invites, "Add passkey" and first-boot setup. `options` is the server's
// PublicKeyCredentialCreationOptions wrapper ({ publicKey }).
function createCredential(options) {
  return navigator.credentials.create({
    publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(options.publicKey ?? options),
  });
}

async function passkey(mode, token) {
  const path = token ? "/auth/invite/" : "/auth/passkey/";
  const { flow, options } = await api(path + mode, "POST", {
    token,
    Username: $("name").value,
  }).catch((e) => {
    // An unknown username is a dead end for sign-in, not a lapsed session.
    if (mode === "login" && (e.status === 401 || e.status === 404))
      throw Error("No passkey found for that account.");
    throw e;
  });
  const registering = mode !== "login";
  const credential = await (
    registering
      ? createCredential(options)
      : navigator.credentials.get({
          publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(options.publicKey),
        })
  ).catch((e) => {
    // The browser's own text for a dismissed prompt is a W3C spec URL; show a plain sentence instead.
    if (!registering && (e?.name === "NotAllowedError" || e?.name === "AbortError"))
      throw Error("Passkey sign-in was canceled or no matching passkey is on this device.");
    throw e;
  });
  await api(path + "finish", "POST", {
    flow,
    token,
    credential: credential.toJSON(),
  });
  if (mode === "register") message("Passkey saved.");
  else location.reload();
}

// Sign-in is Passkey-first. An invite link (`#invite=<token>`, already cleared from the URL) swaps in
// the redemption screen: who the invite is for, one action, or one clear dead end.
function redeem(content) {
  const sheet = $("inviteSheet");
  setupShown = false;
  $("signInSheet").hidden = true;
  $("setupSheet").hidden = true;
  sheet.replaceChildren(h("img", { class: "sheet-mark", src: "/mark.svg", alt: "", width: 64, height: 64 }), ...content);
  sheet.hidden = false;
  $("login").hidden = false;
}
// Administrator setup only matters while the server still accepts a bootstrap key; the
// "First-time setup" link only while a one-time setup code is active.
async function bootstrapToggle() {
  const info = await fetch("/System/Info/Public")
    .then((r) => (r.ok ? r.json() : null))
    .catch(() => null);
  if (info?.BootstrapAvailable === false) $("bootstrap").closest("details").hidden = true;
  $("setupLink").hidden = info?.SetupCodeActive !== true;
}

// ---- first-boot setup (#setup): one-time code from the server, then the first administrator's passkey ----
let setupShown = false;
export const setupOpen = () => setupShown;
const SETUP_ERRORS = {
  401: "Invalid setup code.",
  403: "Setup is already complete or no setup code is active.",
  404: "Setup is already complete or no setup code is active.",
  429: "Too many attempts.",
};
export function showSetup() {
  setupShown = true;
  $("home").hidden = true;
  $("signInSheet").hidden = true;
  $("inviteSheet").hidden = true;
  $("setupSheet").hidden = false;
  $("login").hidden = false;
  message("");
  $("setupCode").focus({ preventScroll: true });
}
async function setup() {
  const code = $("setupCode").value;
  const start = await api("/auth/setup/start", "POST", { code });
  const credential = await createCredential(start.options);
  await api("/auth/setup/finish", "POST", {
    challenge_id: start.challenge_id,
    credential: credential.toJSON(),
  });
  history.replaceState(null, "", "/");
  location.reload();
}
$("setupCode").addEventListener("input", (e) => {
  // Codes are uppercase and carry no spaces, whatever the keyboard or paste produced.
  e.target.value = e.target.value.toUpperCase().replace(/\s+/g, "");
});
on(
  $("setupForm"),
  async () => {
    const submit = $("setupSubmit");
    submit.disabled = true;
    try {
      await setup().catch((e) => {
        if (e?.name === "NotAllowedError" || e?.name === "AbortError")
          throw Error("Passkey setup was canceled.");
        throw Object.assign(Error(SETUP_ERRORS[e?.status] ?? e.message), { status: e?.status });
      });
    } finally {
      submit.disabled = false;
    }
  },
  "submit",
);
$("setupLink").addEventListener("click", () => {
  history.pushState(null, "", "#setup");
  showSetup();
});
$("setupBack").addEventListener("click", () => {
  setupShown = false;
  history.replaceState(null, "", "/");
  $("setupSheet").hidden = true;
  signIn();
});
export async function signIn(token) {
  if (token == null) {
    setupShown = false;
    $("setupSheet").hidden = true;
    $("inviteSheet").hidden = true;
    $("signInSheet").hidden = false;
    $("login").hidden = false;
    await bootstrapToggle();
    return;
  }
  $("home").hidden = true;
  const info = await api("/auth/invite/inspect", "POST", { token }).catch(() => null);
  if (!info?.username)
    return redeem([
      h("h1", { text: "Invite expired" }),
      h("p", { class: "sheet-sub", text: "This invite link has expired or was already used. Ask an administrator for a new one." }),
      h("button", { class: "btn glass fx wide", onclick: () => signIn() }, icon("back"), "Back to sign in"),
    ]);
  redeem([
    h("span", { class: "avatar big", "aria-hidden": "true", text: info.username.slice(0, 1).toUpperCase() }),
    h("h1", { text: "Welcome, " + info.username }),
    h("p", { class: "sheet-sub", text: "Create a passkey to sign in to Corrosion on this device." }),
    h(
      "button",
      {
        id: "redeem",
        class: "btn primary fx wide",
        data: { ui: "passkey" },
        onclick: (e) => {
          e.preventDefault();
          message("");
          passkey("start", token).catch((err) => message(err.message, true));
        },
      },
      icon("passkey"),
      "Continue with passkey",
    ),
  ]);
}
on($("signin"), () => passkey("login"));
on($("register"), () => passkey("register"));
on($("setup"), async () => {
  await api(
    "/auth/bootstrap",
    "POST",
    {},
    { "X-Emby-Token": $("bootstrap").value },
  );
  location.reload();
});
on($("logout"), async () => {
  await stop();
  await api("/account/logout", "POST");
  location.reload();
});

function row(parent, label, action) {
  $(parent).append(
    h(
      "div",
      { class: "row" },
      h("span", { text: label }),
      action ? button("Remove", action, "btn glass small fx", icon("trash")) : null,
    ),
  );
}
async function status() {
  const s = await api("/LiveTv/Status");
  const healthy = s.Guides.length && s.Guides.every(Boolean);
  $("status").replaceChildren(
    !s.Limit || s.Limit > 16 ? document.createDocumentFragment() : h(
      "div",
      {
        class: "meter",
        role: "img",
        "aria-label": s.Used + " of " + s.Limit + " tuners in use",
      },
      Array.from({ length: s.Limit }, (_, i) =>
        h("i", { class: i < s.Used ? "on" : "" }),
      ),
    ),
    h("span", { text: s.Used + " / " + (s.Limit || "unlimited") + " tuners" }),
    h(
      "label",
      { class: "slots" },
      "Max streams",
      h(
        "select",
        {
          data: { ui: "tuner-slots" },
          onchange: (e) => setSlots(e.target),
        },
        [...new Set([0, ...Array.from({ length: 200 }, (_, i) => i + 1), s.Limit])].map((n) =>
          h("option", { value: String(n), selected: n === s.Limit, text: n || "Unlimited" }),
        ),
      ),
    ),
    ...(s.Playlists || []).map((p, i) => h("span", { text: "M3U " + (i + 1) + " · " + p.Used + " / " + (p.Limit || "unlimited") })),
    h("span", { text: s.Viewers.length + " viewers" }),
    h("span", { text: s.Channels + " channels" }),
    h(
      "span",
      { class: "guides" },
      ...s.Guides.map((g) =>
        h("i", { class: "dot-status " + (g ? "ok" : "bad") }),
      ),
      h("span", {
        text: healthy
          ? "Guides healthy"
          : s.Guides.length
            ? "Guide refresh failed"
            : "Guides unconfigured",
      }),
    ),
  );
}
// The provider's concurrent stream limit. Streams in progress continue.
async function setSlots(select) {
  select.disabled = true;
  try {
    await api("/account/tuner", "POST", { slots: Number(select.value) });
    message("Max streams set to " + select.value + ".");
  } catch {
    message("Couldn't change max streams.", true);
  }
  await status().catch(() => {});
  $("status").querySelector("[data-ui=tuner-slots]")?.focus();
}
async function sessions() {
  $("sessions").replaceChildren();
  for (const session of await api("/Sessions"))
    row(
      "sessions",
      [
        session.UserName || "Someone",
        session.DeviceName || session.Client,
        session.NowPlayingItem?.Name ? "Playing " + session.NowPlayingItem.Name : "Idle",
      ]
        .filter(Boolean)
        .join(" · "),
    );
}
// Up to MANY users: the whole list. More: search and "Show more" pages from /account/users.
const PRIMARY_ADMIN = "fe33aa1c45244eff8b212fe6dbd319cb";
const PAGE = 25;
let usersSeq = 0,
  usersLoaded = 0,
  usersTimer,
  currentAdmin = null;
function userRow(u) {
  const me = currentAdmin;
  const admin = me.Policy.IsAdministrator;
  const locked = u.Id === PRIMARY_ADMIN || u.Id === me.Id || (!admin && (u.Policy.IsAdministrator || u.Policy.IsUserManager));
  const update = (label, fields) => button(label, async () => {
    await api("/account/users", "POST", { Username: u.Name, UserId: u.Id, ...fields });
    await refreshAdmin();
  }, "btn glass small fx", icon("key"));
  const isAdmin = !!u.Policy?.IsAdministrator;
  const actions = h(
    "div",
    { class: "row-actions" },
    !admin && locked ? null : h(
      "button",
      {
        type: "button",
        class: "btn glass small fx",
        data: { ui: "user-invite" },
        onclick: (e) => openInvite(e.currentTarget, u).catch((err) => message(err.message, true)),
      },
      icon("userplus"),
      "Invite",
    ),
    !locked && admin && !isAdmin ? update(u.Policy.IsUserManager ? "Remove manager" : "Make manager", { IsUserManager: !u.Policy.IsUserManager }) : null,
    !locked && (u.Policy.EnableLiveTvAccess || u.Policy.LiveTvBlocked) ? update(u.Policy.LiveTvBlocked ? "Allow Live TV" : "Block Live TV", { EnableLiveTvAccess: !!u.Policy.LiveTvBlocked }) : null,
    !locked && admin
      ? button(
          isAdmin ? "Remove admin" : "Make admin",
          async () => {
            await api("/account/users/" + u.Id + "/admin", "POST", { admin: !isAdmin });
            message(isAdmin ? "Removed admin access from " + u.Name + "." : u.Name + " is now an admin.");
            await refreshAdmin();
          },
          "btn glass small fx",
          icon(isAdmin ? "ban" : "key"),
        )
      : null,
    !locked
      ? button(
          "Remove",
          async () => {
            if (confirm("Remove " + u.Name + " and sign out all their devices?")) {
              await api("/account/users/" + u.Id, "DELETE");
              message("Removed " + u.Name + ".");
              await refreshAdmin();
            }
          },
          "btn glass small fx",
          icon("trash"),
        )
      : null,
  );
  $("users").append(
    h(
      "div",
      { class: "row user-row", data: { ui: "user-row" } },
      h(
        "div",
        { class: "row-info" },
        h("strong", { text: u.Name }),
        h("span", { class: "row-role", text: roleText(u) }),
      ),
      actions,
    ),
  );
}
async function loadUsers(reset) {
  const seq = ++usersSeq;
  const q = $("usersSearch").value.trim();
  const page = await api("/account/users?q=" + encodeURIComponent(q) + "&limit=" + PAGE + "&offset=" + (reset ? 0 : usersLoaded));
  // A newer search or page started while this one loaded.
  if (seq !== usersSeq) return;
  if (reset) {
    $("users").replaceChildren();
    usersLoaded = 0;
  }
  page.Items.forEach(userRow);
  usersLoaded += page.Items.length;
  $("usersMore").hidden = usersLoaded >= page.Total;
  if (!page.Total) $("users").replaceChildren(h("p", { class: "empty", data: { ui: "empty" }, text: "No users match “" + q + "”." }));
}
$("usersSearch").addEventListener("input", () => {
  clearTimeout(usersTimer);
  usersTimer = setTimeout(() => loadUsers(true).catch((err) => message(err.message, true)), 150);
});
on($("usersMore"), () => loadUsers(false));
export async function accountData(_, signal) {
  return api("/account", "GET", undefined, {}, signal);
}
export async function renderAccount(d) {
  const { User } = d;
  $("username").textContent = User.Name;
  $("account").querySelector(".account-head .meta").textContent = User.Policy?.IsAdministrator ? "Signed in · Admin" : "Signed in";
  document.querySelector(".avatar").textContent = User.Name.slice(
    0,
    1,
  ).toUpperCase();
  mountQuickConnect($("accountQc"), d);
  paintPrefs();
  const manager = !!User.Policy?.IsUserManager;
  $("adminEntry").hidden = !User.Policy?.IsAdministrator && !manager;
  $("adminEntry").querySelector("h2").textContent = manager ? "User management" : "Admin";
  $("adminEntry").querySelector(".badge").hidden = manager;
  $("adminEntry").querySelector(".hint").textContent = manager
    ? "Manage standard users and send first-time invites."
    : "Manage users, send invites and check server status.";
}
// Playback switches: "Ask if I'm still watching" only applies while autoplay is on.
function paintPrefs() {
  const autoplay = pref("autoplay");
  const paint = (id, on) => {
    $(id).setAttribute("aria-checked", on);
    $(id).querySelector(".pref-state").textContent = on ? "On" : "Off";
  };
  paint("prefAutoplay", autoplay);
  paint("prefStillWatching", autoplay && pref("stillWatching"));
  $("prefStillWatching").disabled = !autoplay;
}
for (const [id, key] of [["prefAutoplay", "autoplay"], ["prefStillWatching", "stillWatching"]])
  $(id).addEventListener("click", () => (setPref(key, !pref(key)), paintPrefs()));
export async function renderAdmin(d) {
  const { User, Users } = d;
  currentAdmin = User;
  setConnectData(d);
  $("admin").querySelector("[data-ui=admin-title]").textContent = User.Policy.IsUserManager ? "User management" : "Admin";
  $("admin").querySelector("[data-ui=invite-open]").hidden = !!User.Policy.IsUserManager;
  $("adminWho").textContent = "Signed in as " + User.Name;
  const total = usersTotal(d);
  const many = total > MANY;
  $("usersTitle").textContent = "Users · " + total.toLocaleString();
  $("usersSearch").hidden = !many;
  $("usersSearch").value = "";
  $("usersSearch").placeholder = "Search " + total.toLocaleString() + " users…";
  $("usersMore").hidden = true;
  usersSeq++;
  $("users").replaceChildren();
  if (many) await loadUsers(true);
  else Users.forEach(userRow);
  $("scan").closest("article").hidden = !User.Policy.IsAdministrator;
  $("scan").hidden = !!User.Policy.LiveOnly;
  if (!User.Policy.IsAdministrator) return;
  // Without Live TV access the guide controls would only answer 403.
  if (User.Policy.EnableLiveTvAccess === false)
    for (const id of ["refresh", "check", "status"]) $(id).hidden = true;
  else if (User.Policy.EnableLiveTvAccess) await status();
  await sessions();
}
const refreshAdmin = async () => renderAdmin(await accountData());

on(
  $("user"),
  async () => {
    await api("/account/users", "POST", {
      Username: $("newname").value,
      MaxParentalRatingScore: $("cap").valueAsNumber,
    });
    $("newname").value = "";
    $("cap").value = "";
    message("User saved.");
    await refreshAdmin();
  },
  "submit",
);
// A server action shows a busy pill, then a toast on success or an inline Retry row on failure.
function busy(button, run, done, failure) {
  const go = async () => {
    const actions = button.closest(".actions");
    actions.parentElement.querySelector("[data-ui=error-state]")?.remove();
    button.setAttribute("aria-busy", "true");
    button.disabled = true;
    try {
      await run();
      if (done) message(done);
    } catch {
      actions.after(errorState(failure, go));
    } finally {
      button.removeAttribute("aria-busy");
      button.disabled = false;
    }
  };
  on(button, go);
}
on($("check"), status);
busy(
  $("refresh"),
  async () => {
    try {
      await api("/LiveTv/Refresh", "POST");
    } finally {
      await status().catch(() => {});
    }
  },
  "Guide refreshed.",
  "Couldn't refresh the guide.",
);
busy(
  $("scan"),
  async () => {
    await api("/Library/Refresh", "POST");
    document.dispatchEvent(new CustomEvent("home-stale", { detail: { library: true } }));
  },
  "Library refreshed.",
  "Couldn't refresh the library.",
);
