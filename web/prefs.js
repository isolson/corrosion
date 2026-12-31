// Playback preferences, kept per browser like the apps keep them per device.
const PREFS = { autoplay: ["corrosion.autoplay", true], stillWatching: ["corrosion.stillWatching", false] };
export function pref(key) {
  const [name, fallback] = PREFS[key];
  try {
    const v = localStorage.getItem(name);
    return v == null ? fallback : v === "1";
  } catch {
    return fallback;
  }
}
export function setPref(key, on) {
  try {
    localStorage.setItem(PREFS[key][0], on ? "1" : "0");
  } catch {}
}
