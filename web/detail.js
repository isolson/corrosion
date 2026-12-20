import { $, api, on, session } from "./api.js";
import { THUMB_WIDTH, art, h, heroWidth, icon, imageUrl, metaLine, percent, runtime } from "./ui.js";
import { card } from "./browse.js";
import { play, playSeries } from "./player.js";

export async function detailData(id) {
  const item = await api("/Items/" + id);
  const series = item.Type === "Series";
  const [seasons, episodes, similar] = await Promise.all([
    series ? api("/Shows/" + id + "/Seasons") : null,
    series ? api("/Shows/" + id + "/Episodes") : null,
    api("/Items/" + id + "/Similar").catch(() => ({ Items: [] })),
  ]);
  return {
    item,
    seasons: seasons?.Items || [],
    episodes: episodes?.Items || [],
    similar: similar.Items || [],
  };
}

function episodeRow(e) {
  const p = percent(e);
  const thumb = art(e, ["Primary", "Thumb", "Backdrop"], THUMB_WIDTH, "thumb");
  if (p) {
    const fillBar = h("i");
    fillBar.style.width = p.toFixed(1) + "%";
    thumb.append(h("span", { class: "progress" }, fillBar));
  }
  thumb.append(h("span", { class: "ep-play", "aria-hidden": "true" }, icon("play")));
  const row = h(
    "button",
    { class: "episode fx", data: { ui: "episode" } },
    thumb,
    h(
      "span",
      { class: "ep-text" },
      h("strong", { text: "E" + (e.IndexNumber || "?") + " · " + e.Name }),
      h("small", { text: runtime(e.RunTimeTicks) }),
      h("span", { class: "ep-overview", text: e.Overview || "" }),
    ),
    e.UserData?.Played
      ? h("span", { class: "played", title: "Watched" }, icon("check"))
      : null,
  );
  on(row, () => play(e));
  return row;
}

function toggleButton(item, { path, key, on: onLabel, off: offLabel, glyph }) {
  const btn = h("button", {
    class: "btn glass fx",
    "aria-pressed": !!item.UserData?.[key],
  });
  const paint = () => {
    const active = !!item.UserData[key];
    btn.setAttribute("aria-pressed", active);
    btn.replaceChildren(
      icon(active ? "check" : glyph),
      active ? onLabel : offLabel,
    );
  };
  item.UserData ||= {};
  paint();
  on(btn, async () => {
    const next = !item.UserData[key];
    await api(
      "/Users/" + session.uid + "/" + path + "/" + item.Id,
      next ? "POST" : "DELETE",
    );
    item.UserData[key] = next;
    paint();
  });
  return btn;
}

export function renderDetail({ item, seasons, episodes, similar }, shared) {
  const root = $("detail");
  root.dataset.id = item.Id;
  const series = item.Type === "Series";
  const src = item.ImageTags?.Backdrop
    ? imageUrl(item.Id, "Backdrop", heroWidth(), item.ImageTags.Backdrop)
    : item.ImageTags?.Primary
      ? imageUrl(item.Id, "Primary", 1280, item.ImageTags.Primary)
      : null;
  const backdrop = h(
    "div",
    { class: "detail-art", data: { ui: "detail-backdrop" } },
    src ? h("img", { src, alt: "" }) : null,
    h("div", { class: "hero-scrim" }),
  );
  if (shared) backdrop.style.viewTransitionName = "hero-art";
  const logo = item.ImageTags?.Logo;
  const title = h(
    "h1",
    { data: { ui: "detail-title" } },
    logo
      ? h("img", { src: imageUrl(item.Id, "Logo", 640, logo), alt: item.Name })
      : item.Name,
  );
  title.classList.toggle("logo", !!logo);
  const started = !!item.UserData?.PlaybackPositionTicks;
  const playBtn = h(
    "button",
    { class: "btn primary fx", data: { ui: "detail-play" } },
    icon("play"),
    started ? "Resume" : "Play",
  );
  on(playBtn, () => (series ? playSeries(item) : play(item)));
  const info = series
    ? [
        seasons.length
          ? seasons.length + (seasons.length === 1 ? " Season" : " Seasons")
          : "Series",
      ]
    : [];
  const lockup = h(
    "div",
    { class: "lockup detail-lockup" },
    title,
    h("p", {
      class: "meta",
      data: { ui: "detail-meta" },
      text: metaLine(item, info),
    }),
    h("p", { class: "overview", text: item.Overview || "" }),
    h(
      "div",
      { class: "actions", data: { group: "h" } },
      playBtn,
      toggleButton(item, {
        path: "PlayedItems",
        key: "Played",
        on: "Watched",
        off: "Mark as Watched",
        glyph: "check",
      }),
      toggleButton(item, {
        path: "FavoriteItems",
        key: "IsFavorite",
        on: "Favorite",
        off: "Favorite",
        glyph: "heart",
      }),
    ),
  );
  const back = h(
    "button",
    {
      class: "icon-btn glass fx back",
      data: { ui: "back" },
      "aria-label": "Back",
    },
    icon("back"),
  );
  back.addEventListener("click", () =>
    document.dispatchEvent(new CustomEvent("close-item")),
  );
  const body = h("div", { class: "detail-body" });
  if (series) {
    const list = h("div", { class: "episodes", data: { group: "v" } });
    const bySeason = (s) =>
      episodes.filter(
        (e) =>
          e.ParentId === s.Id ||
          (e.ParentIndexNumber ?? 1) === (s.IndexNumber ?? 1),
      );
    const paint = (s) => {
      const rows = (s ? bySeason(s) : episodes).map(episodeRow);
      list.replaceChildren(
        ...(rows.length
          ? rows
          : [h("p", { class: "empty", data: { ui: "empty" }, text: "No episodes in this season." })]),
      );
    };
    const pills = seasons.map((s, i) =>
      h(
        "button",
        {
          class: "seg fx",
          "aria-pressed": i === 0,
          onclick: () => {
            pills.forEach((p) => p.setAttribute("aria-pressed", p === pills[i]));
            paint(s);
          },
        },
        icon("layers"),
        s.Name || "Season " + (s.IndexNumber ?? i + 1),
      ),
    );
    paint(seasons[0]);
    body.append(
      h(
        "div",
        {
          class: "seasons",
          data: { ui: "season-select", group: "h" },
          role: "group",
          "aria-label": "Seasons",
        },
        pills,
      ),
      list,
    );
  }
  if (similar.length)
    body.append(
      h(
        "section",
        { class: "shelf-section" },
        h("h2", { class: "shelf-title", text: "You Might Also Like" }),
        h(
          "div",
          { class: "rail", data: { group: "h" } },
          similar.map((i) => card(i)),
        ),
      ),
    );
  root.replaceChildren(backdrop, back, lockup, body);
}
