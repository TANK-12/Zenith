// The Music place and the one player. zenithd lists the files in the music folders and
// serves them only at a sound level that lets music play; the player follows the same
// rule here, pausing the moment sound is turned down.

import { icon } from "../../zenith-ui/src/index.js";
import { filterBox } from "./filter.js";
import { nextIndex } from "./logic/frame.js";
import { trackMatches, trackTitle, trackWhere } from "./logic/music.js";

// A list of this many tracks or more gets a filter above it.
const FILTER_FROM = 13;

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

const LEVEL_WORDS = { off: "Off", touches: "Touches", full: "Full" };

export class Player {
  constructor(audio, say) {
    this.audio = audio;
    this.say = say;
    this.tracks = [];
    this.at = -1;
    this.onchange = () => {};
    audio.addEventListener("ended", () => this.next());
    audio.addEventListener("play", () => this.onchange());
    audio.addEventListener("pause", () => this.onchange());
    audio.addEventListener("error", () => {
      if (this.at >= 0) this.say("That track would not play", { error: true });
      this.onchange();
    });
  }

  get current() {
    return this.tracks[this.at] ?? null;
  }

  get playing() {
    return !this.audio.paused && !this.audio.ended;
  }

  play(id) {
    const i = this.tracks.findIndex((t) => t.id === id);
    if (i < 0) return false;
    this.at = i;
    this.audio.src = `/api/music/play/${encodeURIComponent(id)}`;
    this.audio.play().catch(() => {});
    this.onchange();
    return true;
  }

  toggle() {
    if (!this.current) {
      if (this.tracks.length) this.play(this.tracks[0].id);
      return;
    }
    if (this.playing) this.audio.pause();
    else this.audio.play().catch(() => {});
  }

  next() {
    const i = nextIndex(this.at, this.tracks.length);
    if (i >= 0) this.play(this.tracks[i].id);
  }

  /** Sound turned down: stop, keeping the place in the track. */
  hush(level) {
    if (this.playing) {
      this.audio.pause();
      this.say(`Music paused: Sound is ${LEVEL_WORDS[level] ?? level}`);
    }
  }
}

/** The Music place: what plays, the folders, and every track. */
export async function music(page, ctx) {
  const player = ctx.player;
  let answer;
  try {
    answer = await ctx.core.get("/api/music");
  } catch (err) {
    if (!ctx.live()) return;
    page.replaceChildren(
      el("p", "z-help", `Music could not load: ${err.message}.`),
    );
    return;
  }
  if (!ctx.live()) return;
  const playingId = player.current?.id;
  player.tracks = answer.tracks;
  player.at = player.tracks.findIndex((t) => t.id === playingId);
  // The playing track's folder was removed: stop its audio rather than leave it orphaned.
  if (playingId && player.at < 0 && player.playing) player.audio.pause();

  const now = el("section", "zs-section zs-now");
  now.id = "music-now";
  // Player while nothing plays; Now playing while a track does (draw keeps it current).
  const heading = el("h2", "zs-heading", "Player");
  now.append(heading);
  const line = el("p", "zs-now-line");
  const controls = el("div", "zs-now-controls");
  const playBtn = el("button", "z-btn z-btn-primary");
  playBtn.type = "button";
  const nextBtn = el("button", "z-btn z-btn-secondary");
  nextBtn.type = "button";
  nextBtn.innerHTML = `${icon("next", { size: 16 })}<span>Next</span>`;
  controls.append(playBtn, nextBtn);
  now.append(line, controls);

  // While music cannot play, the notice takes the buttons' place.
  if (!answer.plays) {
    line.hidden = true;
    controls.hidden = true;
    const gate = el("div", "zs-gate");
    gate.append(
      el(
        "p",
        "z-help",
        `Sound is ${
          LEVEL_WORDS[answer.level] ?? answer.level
        }. Music plays only at Full.`,
      ),
    );
    const full = el("button", "z-btn z-btn-secondary", "Set Sound to Full");
    full.type = "button";
    full.addEventListener("click", () => {
      full.disabled = true;
      ctx.settings.commit("sound.level", "full");
    });
    gate.append(full);
    now.append(gate);
  }

  const draw = () => {
    const t = player.current;
    heading.textContent = t && player.playing ? "Now playing" : "Player";
    line.textContent = t
      ? `${trackTitle(t.title)} · ${trackWhere(t)}`
      : answer.plays
      ? "Nothing yet. Pick a track below."
      : "Nothing is playing.";
    playBtn.innerHTML = player.playing
      ? `${icon("pause", { size: 16 })}<span>Pause</span>`
      : `${icon("play", { size: 16 })}<span>Play</span>`;
    const off = !answer.plays || !player.tracks.length;
    playBtn.disabled = off;
    nextBtn.disabled = off;
    for (const b of page.querySelectorAll(".zs-track")) {
      const mine = t?.id === b.dataset.track;
      b.setAttribute("aria-current", String(mine));
      b.dataset.playing = String(mine && player.playing);
    }
  };
  playBtn.addEventListener("click", () => player.toggle());
  nextBtn.addEventListener("click", () => player.next());
  player.onchange = draw;

  const folders = el("section", "zs-section");
  folders.id = "music-folders";
  folders.append(el("h2", "zs-heading", "Folders"));
  const fl = el("ul", "zs-list");
  for (const f of answer.folders) {
    const li = el("li", "zs-row");
    li.append(
      el("span", "zs-row-text", f.folder),
      el(
        "span",
        "z-meta",
        f.problem ? `Not read: ${f.problem}` : `${f.tracks} tracks`,
      ),
    );
    fl.append(li);
  }
  const change = el("button", "zs-link", "Change folders");
  change.type = "button";
  change.addEventListener("click", () => ctx.showSetting("music.folders"));
  folders.append(fl, change);

  const tracks = el("section", "zs-section");
  tracks.id = "music-tracks";
  tracks.append(el("h2", "zs-heading", "Tracks"));
  const missing = el("p", "z-help zs-none");
  missing.hidden = true;
  if (answer.tracks.length >= FILTER_FROM) {
    const { box, input } = filterBox("Filter tracks", () => {
      let shown = 0;
      for (const li of tl.children) {
        const t = answer.tracks.find((x) => x.id === li.dataset.track);
        li.hidden = !trackMatches(t, input.value);
        if (!li.hidden) shown += 1;
      }
      missing.hidden = shown > 0;
      missing.textContent = `No tracks match "${input.value.trim()}".`;
      flow();
    });
    box.classList.add("zs-track-filter");
    tracks.append(box, missing);
  }
  if (!answer.tracks.length) {
    tracks.append(
      el("p", "z-help", "No sound files in these folders yet."),
    );
  }
  const tl = el("ul", "zs-list zs-grid-list zs-track-list");
  for (const t of answer.tracks) {
    const li = el("li");
    li.dataset.track = t.id;
    const b = el("button", "zs-track");
    b.type = "button";
    b.dataset.track = t.id;
    b.disabled = !answer.plays;
    if (!answer.plays) {
      b.title = `Sound is ${
        LEVEL_WORDS[answer.level] ?? answer.level
      } — set Sound level to Full to play`;
    }
    // A quiet play glyph at rest; the playing track shows pause instead (CSS swaps them).
    const glyph = el("span", "zs-track-glyph");
    glyph.setAttribute("aria-hidden", "true");
    glyph.innerHTML = icon("play", { size: 16 }) + icon("pause", { size: 16 });
    b.append(
      glyph,
      el("span", "zs-row-text", trackTitle(t.title)),
      el("span", "z-meta", trackWhere(t)),
    );
    b.addEventListener("click", () => player.play(t.id));
    li.append(b);
    tl.append(li);
  }
  tracks.append(tl);
  // Two or three columns read down each column first: the rows are the shown tracks over
  // the columns the grid draws now, so a filter or a new width flows them again. The
  // columns are counted as auto-fill counts them (the computed track list would also
  // count the extra columns a column flow makes before its rows are set).
  const flow = () => {
    const css = getComputedStyle(tl);
    const gap = parseFloat(css.columnGap) || 0;
    const min = parseFloat(css.getPropertyValue("--zs-col-min")) || 1;
    const cols = Math.floor((tl.clientWidth + gap) / (min + gap));
    const shown = [...tl.children].filter((li) => !li.hidden).length;
    tl.style.setProperty(
      "--zs-track-rows",
      String(Math.max(1, Math.ceil(shown / Math.max(1, cols)))),
    );
  };
  new ResizeObserver(flow).observe(tl);
  if (answer.truncated) {
    tracks.append(
      el("p", "z-help", "There are more files than Zenith lists at once."),
    );
  }
  const columns = el("div", "zs-columns zs-pair");
  columns.append(now, folders);
  page.replaceChildren(columns, tracks);
  flow();
  draw();
}
