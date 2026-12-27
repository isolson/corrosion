import { $, api, message, session } from "./api.js";
import { errorState, initFx, skipTransition, transition } from "./ui.js";
import { cachedHome, homeData, homeNeedsRefresh, renderHome, resetHomeView, updateHome } from "./browse.js";
import { detailData, renderDetail } from "./detail.js";
import { accountData, renderAccount, renderAdmin, setupOpen, showSetup, signIn } from "./account.js";
import { closeInvite, connectData, connectLink, leaveConnect, renderConnect } from "./connect.js";
import { focusSearch, leaveSearch, renderSearch } from "./search.js";
import { stop } from "./player.js";

// The URL fragment is the route: `#/item/{id}`, `#/connect` (or the `#connect` shortcut, both with an optional
// `?code=<6 digits>&return=corrosion` from an app's sign-in sheet), `#/play/{id}`
// (the player's own history entry), `#setup` (first-boot administrator setup, signed out only) and
// `#invite=<token>` (cleared as soon as it is read).
const route = () => {
  const hash = location.hash;
  const item = hash.match(/^#\/item\/([\w-]+)/);
  if (item) return { item: item[1] };
  const connect = hash.match(/^#\/?connect\/?(?:\?(.*))?$/);
  if (connect) return { connect: true, link: connect[1] === undefined ? null : new URLSearchParams(connect[1]) };
  if (/^#\/?admin\/?$/.test(hash)) return { admin: true };
  if (/^#\/?setup\/?$/.test(hash)) return { setup: true };
  if (hash.startsWith("#/play/")) return { play: true };
  if (/^#\/live\/?$/.test(hash)) return { live: true };
  if (/^#\/search\/?$/.test(hash)) return { search: true };
  if (hash.startsWith("#invite=")) return { invite: hash.slice(8) };
  return {};
};
function takeInvite() {
  const { invite } = route();
  if (invite !== undefined) history.replaceState(null, "", "/");
  return invite ?? null;
}
const invite = takeInvite();

let tabs = [...document.querySelectorAll("[data-tab]:not([hidden])")];
const views = {
  browse: $("browse"),
  detail: $("detail"),
  search: $("search"),
  live: $("live"),
  account: $("account"),
  admin: $("admin"),
  connect: $("connect"),
};
const LOADERS = {
  Movie: [homeData, renderHome, "browse"],
  Series: [homeData, renderHome, "browse"],
  Account: [accountData, renderAccount, "account"],
};
if (tabs.some((b) => b.dataset.tab === "Live")) {
  let liveMod, livePromise;
  const loadLive = () => (livePromise ||= import("./live.js").then((m) => (liveMod = m)));
  LOADERS.Live = [
    async (_, signal) => (await loadLive()).liveData(signal),
    (d) => liveMod.renderLive(d),
    "live",
  ];
}
// Live TV is a tab only for users whose policy allows it; `#/live` falls back to Home otherwise.
function hideLive() {
  delete LOADERS.Live;
  tabs = tabs.filter((b) => b.dataset.tab !== "Live");
  document.querySelector("[data-tab=Live]")?.setAttribute("hidden", "");
}
let homeTab = "Movie", tab = homeTab,
  gen = 0,
  navAbort = null,
  returnTo = null,
  searchBack = null,
  placed = false;

const show = (name) => {
  for (const [k, v] of Object.entries(views)) v.hidden = k !== name;
  document.body.dataset.view = name;
};
const current = () => Object.keys(views).find((k) => !views[k].hidden);
function indicator(instant) {
  const on = tabs.find((b) => b.getAttribute("aria-current") === "page" && b.closest("nav"));
  const ind = document.querySelector(".nav-ind");
  const w = on ? on.offsetWidth : 0;
  const x = w ? on.offsetLeft : 0;
  ind.classList.toggle("instant", !!instant);
  ind.style.opacity = w ? "" : "0";
  if (!w) return;
  ind.style.width = w + "px";
  ind.style.transform = "translateX(" + x + "px)";
}
// `remember: false` highlights a tab (or none) for a screen that is not a tab, e.g. Search.
function setTab(t, remember = true) {
  if (remember) tab = t;
  for (const b of tabs)
    (b.toggleAttribute("aria-current", false),
      b.dataset.tab === t && b.setAttribute("aria-current", "page"));
  const find = $("home").querySelector("[data-ui=search-entry]");
  if (t === "Search") find.setAttribute("aria-current", "page");
  else find.removeAttribute("aria-current");
  if (t !== "Search") find.querySelector(".lbl").textContent = t === "Live" ? "Search Live TV" : "Search";
  indicator(!placed);
  placed = true;
}
window.addEventListener("resize", () => indicator(true));

function libraryError(t) {
  resetHomeView();
  $("hero").hidden = $("resume").hidden = true;
  document.querySelector("[data-ui=skeleton]")?.remove();
  $("browse").setAttribute("data-bare", "");
  const row = errorState("Couldn't load your library.", () => guard(navigate(t)));
  row.classList.add("page-error");
  $("shelves").replaceChildren(row);
}
function cancelNav() {
  navAbort?.abort();
  navAbort = null;
  $("stage").removeAttribute("aria-busy");
  skipTransition();
}
async function navigate(t) {
  const g = ++gen;
  const hadTab = placed;
  const [load, render, view] = LOADERS[t];
  const fromOverlay = !views.detail.hidden || !views.connect.hidden || !views.search.hidden || !views.admin.hidden;
  const sameBrowse = !fromOverlay && view === "browse" && current() === "browse" && hadTab;
  const cached = view === "browse" ? cachedHome(t) : null;
  cancelNav();
  navAbort = new AbortController();
  const { signal } = navAbort;
  // Highlight optimistically so the pill moves right away; commit `tab` only on render.
  setTab(t, false);
  const finish = async (data) => {
    leaveConnect();
    leaveSearch();
    closeInvite();
    returnTo = null;
    if (location.hash) history.replaceState(null, "", location.pathname);
    const animateShelves = sameBrowse && tab !== t;
    const apply = () => {
      if (g !== gen) return;
      tab = t;
      if (data) render(data, animateShelves ? { animate: true } : undefined);
      else libraryError(t);
      show(view);
      window.scrollTo(0, 0);
    };
    // Switching Movies ↔ Shows inside #browse swaps shelves directly without a full-root
    // view transition snapshot, keeping the hero steady and the nav pill responsive.
    if (sameBrowse) apply();
    else await transition(apply, fromOverlay ? "back" : "tab");
    // Re-measure after the transition: the pill must not keep a position captured mid-transition.
    if (g === gen && !sameBrowse) indicator(true);
  };
  if (cached) {
    await finish(cached);
    if (g === gen && homeNeedsRefresh(t)) {
      load(t, signal, { resetLetter: false })
        .then((fresh) => {
          if (g !== gen || !fresh) return;
          if (current() === "browse" && tab === t) updateHome(fresh);
        })
        .catch(() => {});
    }
    return;
  }
  $("stage").setAttribute("aria-busy", "true");
  let data = null;
  try {
    data = await load(t, signal);
  } catch (e) {
    if (g !== gen || e?.name === "AbortError") return;
    // The library is the one screen that gets an inline error row; the others raise a toast.
    if (view !== "browse" || e.status === 401) {
      if (hadTab) setTab(tab, false);
      throw e;
    }
  } finally {
    if (navAbort?.signal === signal) $("stage").removeAttribute("aria-busy");
  }
  if (g !== gen) return;
  await finish(data);
}

async function openItem(id, el, push = true) {
  const g = ++gen;
  cancelNav();
  if (placed) setTab(tab, false);
  const data = await detailData(id);
  if (g !== gen) return;
  const shared = el?.querySelector("[data-ui=card-art]") || null;
  if (!returnTo) returnTo = { view: current(), y: scrollY };
  if (push) history.pushState({ item: id }, "", "#/item/" + id);
  if (shared) shared.style.viewTransitionName = "hero-art";
  let backdrop;
  await transition(() => {
    if (g !== gen) return;
    if (shared) shared.style.viewTransitionName = "";
    renderDetail(data, !!shared);
    backdrop = $("detail").querySelector("[data-ui=detail-backdrop]");
    show("detail");
    window.scrollTo(0, 0);
  }, "detail");
  if (backdrop) backdrop.style.viewTransitionName = "";
}

async function closeItem() {
  if (views.detail.hidden) return;
  const id = $("detail").dataset.id;
  const backdrop = $("detail").querySelector("[data-ui=detail-backdrop]");
  const back = returnTo || { view: LOADERS[tab][2], y: 0 };
  returnTo = null;
  gen++;
  if (backdrop) backdrop.style.viewTransitionName = "hero-art";
  let target;
  await transition(() => {
    if (backdrop) backdrop.style.viewTransitionName = "";
    show(back.view);
    window.scrollTo(0, back.y);
    target = [...document.querySelectorAll("[data-ui=card]")]
      .find((c) => c.dataset.id === id && c.offsetParent)
      ?.querySelector("[data-ui=card-art]");
    if (target) target.style.viewTransitionName = "hero-art";
  }, "back");
  if (target) target.style.viewTransitionName = "";
}

// The Connect a TV hub is a history entry like the detail screen: Back returns to where it was opened.
// `link` carries an app's `?code=…&return=…`; the URL keeps only `#/connect`, so the code stays out of history.
async function openConnect(push = true, link = null) {
  if (!views.connect.hidden) {
    if (link) (connectLink(link), history.replaceState(history.state, "", "#/connect"));
    return;
  }
  const g = ++gen;
  cancelNav();
  if (placed) setTab(tab, false);
  const data = await connectData();
  if (g !== gen) return;
  if (!returnTo) returnTo = { view: current(), y: scrollY };
  returnTo.tab = tab;
  if (push) history.pushState({ connect: true }, "", "#/connect");
  else if (location.hash !== "#/connect") history.replaceState(history.state, "", "#/connect");
  await transition(() => {
    if (g !== gen) return;
    renderConnect(data);
    if (link) connectLink(link);
    setTab("Account");
    show("connect");
    window.scrollTo(0, 0);
  }, "detail");
}
async function closeConnect() {
  if (views.connect.hidden) return;
  const back = returnTo || { view: LOADERS[tab][2], y: 0 };
  returnTo = null;
  gen++;
  leaveConnect();
  await transition(() => {
    if (back.tab) setTab(back.tab);
    show(back.view);
    window.scrollTo(0, back.y);
  }, "back");
}

async function openAdmin(push = true) {
  if (!session.admin && !session.manager) {
    if (location.hash) history.replaceState(null, "", location.pathname);
    return;
  }
  if (!views.admin.hidden) return;
  const g = ++gen;
  cancelNav();
  if (placed) setTab(tab, false);
  const data = await accountData();
  if (g !== gen) return;
  if (!returnTo) returnTo = { view: current(), y: scrollY, tab };
  if (push) history.pushState({ admin: true }, "", "#/admin");
  else if (location.hash !== "#/admin") history.replaceState(history.state, "", "#/admin");
  await transition(() => {
    if (g !== gen) return;
    renderAdmin(data);
    show("admin");
    window.scrollTo(0, 0);
  }, "detail");
}
async function closeAdmin() {
  if (views.admin.hidden) return;
  const back = returnTo || { view: LOADERS[tab][2], y: 0, tab };
  returnTo = null;
  gen++;
  closeInvite();
  await transition(() => {
    if (back.tab) setTab(back.tab);
    show(back.view);
    window.scrollTo(0, back.y);
  }, "back");
}

// Search is a history entry like the Connect hub: Back (or Escape) returns to the screen it was opened from.
// On Live TV, Search searches the guide in place instead.
async function openSearch(push = true) {
  if (!views.search.hidden) return focusSearch();
  if (!views.detail.hidden) return;
  if (push && !views.live.hidden && views.live.querySelector("[data-ui=live-filter]")) {
    document.dispatchEvent(new CustomEvent("live-search"));
    return;
  }
  const g = ++gen;
  cancelNav();
  searchBack = { view: current(), y: scrollY, tab };
  if (push) history.pushState({ search: true }, "", "#/search");
  else if (location.hash !== "#/search") history.replaceState(history.state, "", "#/search");
  await transition(() => {
    if (g !== gen) return;
    renderSearch();
    setTab("Search", false);
    show("search");
    window.scrollTo(0, 0);
  }, "tab");
  if (g === gen) focusSearch();
}
async function closeSearch() {
  if (views.search.hidden) return;
  const back = searchBack || { view: LOADERS[tab][2], y: 0, tab };
  searchBack = null;
  gen++;
  leaveSearch();
  await transition(() => {
    setTab(back.tab);
    show(back.view);
    window.scrollTo(0, back.y);
  }, "back");
}

// `#/live` opens the guide, or redirects to Home when the user has no Live TV.
async function openLive() {
  if (LOADERS.Live) return navigate("Live");
  await navigate(homeTab);
  history.replaceState(null, "", "#/home");
}
const guard = (promise) => promise.catch((e) => message(e.message, true));
document.addEventListener("open-item", (e) =>
  guard(openItem(e.detail.id, e.detail.el)),
);
document.addEventListener("close-item", () =>
  history.state?.item ? history.back() : guard(closeItem()),
);
document.addEventListener("open-connect", () => guard(openConnect()));
document.addEventListener("open-admin", () => guard(openAdmin()));
document.addEventListener("close-admin", () =>
  history.state?.admin ? history.back() : guard(closeAdmin()),
);
document.addEventListener("open-search", () => guard(openSearch()));
document.addEventListener("close-search", () =>
  history.state?.search ? history.back() : guard(closeSearch()),
);
document.addEventListener("close-connect", () =>
  history.state?.connect ? history.back() : guard(closeConnect()),
);

// One handler for Back/Forward and for fragment navigations: make the visible screen match the URL.
async function sync() {
  closeInvite();
  // A history pop while the player is open closes the player and nothing else: the screen under it stays.
  if (document.body.dataset.player) await stop({ pop: true });
  const r = route();
  if (r.invite !== undefined) {
    history.replaceState(null, "", "/");
    return signIn(r.invite);
  }
  // First-boot setup is a signed-out screen: a signed-in browser drops the fragment, and Back from
  // the setup screen returns to sign-in.
  if (r.setup) {
    if (!session.uid) return showSetup();
    return history.replaceState(null, "", "/");
  }
  if (setupOpen()) return signIn();
  if (r.play) return;
  if (r.live) return guard(openLive());
  if (r.item) {
    if (views.detail.hidden || $("detail").dataset.id !== r.item) await openItem(r.item, null, false);
  } else if (r.connect) await openConnect(false, r.link);
  else if (r.admin) await openAdmin(false);
  else if (r.search) {
    if (!views.detail.hidden) await closeItem();
    else await openSearch(false);
  } else if (!views.detail.hidden) await closeItem();
  else if (!views.connect.hidden) await closeConnect();
  else if (!views.admin.hidden) await closeAdmin();
  else if (!views.search.hidden) await closeSearch();
}
window.addEventListener("popstate", () => guard(sync()));
document.addEventListener("keydown", (e) => {
  if (
    e.key === "Escape" &&
    !document.body.dataset.player &&
    !e.target.closest?.("input, select")
  ) {
    if (!views.detail.hidden) document.dispatchEvent(new CustomEvent("close-item"));
    else if (!views.connect.hidden) document.dispatchEvent(new CustomEvent("close-connect"));
    else if (!views.admin.hidden) document.dispatchEvent(new CustomEvent("close-admin"));
    else if (!views.search.hidden) document.dispatchEvent(new CustomEvent("close-search"));
  }
  // `/` opens Search from anywhere that is not a text field or the player.
  if (
    e.key === "/" &&
    !e.ctrlKey && !e.metaKey && !e.altKey &&
    !document.body.dataset.player &&
    !$("home").hidden &&
    !e.target.closest?.("input, textarea, select, [contenteditable]")
  ) {
    e.preventDefault();
    document.dispatchEvent(new CustomEvent("open-search"));
  }
});
document
  .querySelector("[data-ui=search-entry]")
  .addEventListener("click", () => document.dispatchEvent(new CustomEvent("open-search")));
for (const b of document.querySelectorAll("[data-ui=connect-entry]"))
  b.addEventListener("click", () => document.dispatchEvent(new CustomEvent("open-connect")));
document
  .querySelector("[data-ui=connect-back]")
  .addEventListener("click", () => document.dispatchEvent(new CustomEvent("close-connect")));
for (const b of document.querySelectorAll("[data-ui=admin-entry]"))
  b.addEventListener("click", () => document.dispatchEvent(new CustomEvent("open-admin")));
document
  .querySelector("[data-ui=admin-back]")
  .addEventListener("click", () => document.dispatchEvent(new CustomEvent("close-admin")));

addEventListener("offline", () => message("You're offline.", true));
addEventListener("online", () => {
  if ($("message").textContent === "You're offline.") message("");
});
initFx();
addEventListener(
  "scroll",
  () => document.body.toggleAttribute("data-scrolled", scrollY > 48),
  { passive: true },
);
for (const b of tabs)
  b.addEventListener("click", () => guard(navigate(b.dataset.tab)));
$("home")
  .querySelector("[data-ui=brand]")
  .addEventListener("click", (e) => {
    e.preventDefault();
    guard(navigate(homeTab));
  });

const start = route();
const account = invite !== null ? Promise.resolve(null) : api("/Users/Me");
account
  .then(async (me) => {
    if (!me) return signIn(invite);
    session.uid = me.Id;
    session.admin = !!me.Policy?.IsAdministrator;
    session.manager = !!me.Policy?.IsUserManager;
    if (me.Policy?.EnableLiveTvAccess === false) hideLive();
    if (me.Policy?.LiveOnly) {
      for (const b of tabs) if (["Movie", "Series"].includes(b.dataset.tab)) b.hidden = true;
      tabs = tabs.filter((b) => !b.hidden);
      homeTab = LOADERS.Live ? "Live" : "Account";
      $("home").querySelector("[data-ui=search-entry]").hidden = !LOADERS.Live;
    }
    $("home").hidden = false;
    if (start.live) await openLive();
    else await navigate(homeTab);
    // A deep link lands on Home first so that Back returns to Home, not to the previous site.
    if (start.item) await openItem(start.item, null, true);
    // A signed-out visitor keeps the fragment: passkey sign-in reloads the page and lands here.
    else if (start.connect) await openConnect(true, start.link);
    else if (start.admin) await openAdmin(true);
    else if (start.search) await openSearch(true);
    indicator(true);
  })
  .catch((e) => {
    if (e.status === 401 && start.setup) return showSetup();
    signIn();
    if (e.status !== 401) message(e.message, true);
  });
