// Zenith Media: Listen, Visualiser, Watch, and Read & Look in one calm place.
// Replaces 15 scattered Forge media, visualiser and reader apps while obeying
// Zenith's single header, Sound level gate, Motion setting, and OKLCH tokens.

import { icon, openMenu } from "../../zenith-ui/src/index.js";
import { filterBox } from "./filter.js";
import {
  activePositions,
  filterMediaItems,
  formatSize,
  formatTime,
  nextRepeatMode,
  nextTrackIndex,
  prevTrackIndex,
  REPEAT_LABELS,
  SPEEDS,
  tracksInCollection,
  VIZ_STYLES,
} from "./logic/media.js";
import { trackTitle, trackWhere } from "./logic/music.js";
import { pdfPreviewFilename } from "./logic/studio.js";

const FILTER_FROM = 8;
const LEVEL_WORDS = { off: "Off", touches: "Touches", full: "Full" };
const VIEWS = [
  {
    id: "listen",
    label: "Listen",
    tip: "Local music tracks, favourites, playlists and playback controls",
  },
  {
    id: "visualiser",
    label: "Visualiser",
    tip:
      "Live Web Audio spectrum, wave and halo visualiser using Zenith tokens",
  },
  {
    id: "watch",
    label: "Watch",
    tip: "Local video player with carry-on resume positions and speed controls",
  },
  {
    id: "read",
    label: "Read & Look",
    tip: "Distraction-free Markdown/PDF reader and local picture gallery",
  },
];

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

export class Player {
  constructor(audio, say) {
    this.audio = audio;
    this.say = say;
    this.tracks = [];
    this.at = -1;
    this.shuffle = false;
    this.repeat = "one";
    this.rate = 1;
    this.onchange = () => {};
    this.ontime = () => {};
    this.onsaveposition = null;
    this._audioCtx = null;
    this._analyser = null;
    this._source = null;
    this._lastSavedAt = 0;
    this._pendingSeek = 0;

    audio.addEventListener("ended", () => {
      if (this.current) this._reportPosition(true);
      this.next({ manual: false });
    });
    audio.addEventListener("play", () => {
      this._resumeCtx();
      this.onchange();
    });
    audio.addEventListener("pause", () => {
      this._reportPosition(false);
      this.onchange();
    });
    audio.addEventListener("loadedmetadata", () => {
      audio.playbackRate = this.rate;
      if (this._pendingSeek > 0 && Number.isFinite(audio.duration)) {
        audio.currentTime = Math.min(
          this._pendingSeek,
          Math.max(0, audio.duration - 2),
        );
        this._pendingSeek = 0;
      }
      this.ontime();
    });
    audio.addEventListener("timeupdate", () => {
      this.ontime();
      const now = Date.now();
      if (this.playing && now - this._lastSavedAt > 5000) {
        this._lastSavedAt = now;
        this._reportPosition(false);
      }
    });
    audio.addEventListener("volumechange", () => this.onchange());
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

  _reportPosition(clear) {
    const t = this.current;
    if (!t || !this.onsaveposition) return;
    const sec = Number(this.audio.currentTime) || 0;
    const dur = Number(this.audio.duration) || 0;
    this.onsaveposition({
      id: t.id,
      kind: "audio",
      title: trackTitle(t.title),
      seconds: sec,
      duration: Number.isFinite(dur) ? dur : 0,
      clear,
    });
  }

  _resumeCtx() {
    if (this._audioCtx?.state === "suspended") {
      this._audioCtx.resume().catch(() => {});
    }
  }

  /** Lazily hooks Web Audio AnalyserNode only when Visualiser is actually viewed. */
  ensureAnalyser() {
    if (this._analyser) {
      this._resumeCtx();
      return this._analyser;
    }
    const Ctx = globalThis.AudioContext || globalThis.webkitAudioContext;
    if (!Ctx) return null;
    try {
      const ctx = new Ctx();
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 128;
      analyser.smoothingTimeConstant = 0.82;
      const source = ctx.createMediaElementSource(this.audio);
      source.connect(analyser);
      analyser.connect(ctx.destination);
      this._audioCtx = ctx;
      this._analyser = analyser;
      this._source = source;
      return analyser;
    } catch {
      return null;
    }
  }

  play(id, { seek = 0 } = {}) {
    const i = this.tracks.findIndex((t) => t.id === id);
    if (i < 0) return false;
    if (this.current && this.current.id !== id) this._reportPosition(false);
    this.at = i;
    this._pendingSeek = Number(seek) > 0 ? Number(seek) : 0;
    this._lastSavedAt = Date.now();
    this.audio.src = `/api/music/play/${encodeURIComponent(id)}`;
    this.audio.playbackRate = this.rate;
    this.audio.play().catch(() => {});
    if (globalThis.navigator?.mediaSession) {
      try {
        navigator.mediaSession.metadata = new MediaMetadata({
          title: trackTitle(this.tracks[i].title),
          artist: trackWhere(this.tracks[i]),
          album: "Zenith Media",
        });
      } catch {
        // Optional browser API.
      }
    }
    this.onchange();
    return true;
  }

  toggle() {
    if (!this.current) {
      if (this.tracks.length) this.play(this.tracks[0].id);
      return;
    }
    if (this.playing) this.audio.pause();
    else {
      this._resumeCtx();
      this.audio.play().catch(() => {});
    }
  }

  next({ manual = true } = {}) {
    const i = nextTrackIndex(this.at, this.tracks.length, {
      repeat: this.repeat,
      shuffle: this.shuffle,
      manual,
    });
    if (i >= 0) this.play(this.tracks[i].id);
  }

  prev() {
    if (this.audio.currentTime > 3) {
      this.audio.currentTime = 0;
      this.ontime();
      return;
    }
    const i = prevTrackIndex(this.at, this.tracks.length);
    if (i >= 0) this.play(this.tracks[i].id);
  }

  skip(delta) {
    if (!this.current || !Number.isFinite(this.audio.duration)) return;
    this.audio.currentTime = Math.max(
      0,
      Math.min(this.audio.duration, this.audio.currentTime + delta),
    );
    this.ontime();
  }

  setRate(rate) {
    this.rate = rate;
    this.audio.playbackRate = rate;
    this.onchange();
  }

  toggleShuffle() {
    this.shuffle = !this.shuffle;
    this.onchange();
  }

  cycleRepeat() {
    this.repeat = nextRepeatMode(this.repeat);
    this.onchange();
  }

  /** Sets the active playback queue (e.g. Favourites or a playlist) while keeping the current track index synced. */
  setQueue(list) {
    const curId = this.current?.id;
    this.tracks = Array.isArray(list) ? [...list] : [];
    this.at = curId ? this.tracks.findIndex((t) => t.id === curId) : -1;
  }

  /** Sound turned down: stop, keeping the place in the track. */
  hush(level) {
    if (this.playing) {
      this.audio.pause();
      this.say(`Media paused: Sound is ${LEVEL_WORDS[level] ?? level}`);
    }
  }
}

// Persisted in-session UI choices so switching places and coming back feels natural.
let activeView = "listen";
let activeCollection = "all";
let activeVizStyle = "spectrum";
let activeVideoId = null;
let activeReadId = null;
let activeImageIndex = -1;
let readerScale = 100;
let activeCleanup = null;

/** Tears down active Media listeners/observers when navigating away from Media. */
export function leaveMedia() {
  if (activeCleanup) {
    const fn = activeCleanup;
    activeCleanup = null;
    fn();
  }
}

/** The Media place: Listen, Visualiser, Watch, and Read & Look. */
export async function music(page, ctx) {
  leaveMedia();
  const player = ctx.player;
  const params = new URLSearchParams(globalThis.location?.search ?? "");
  const nav = ctx.navEntry ?? null;
  if (nav) {
    activeView = nav.view && VIEWS.some((v) => v.id === nav.view)
      ? nav.view
      : "listen";
    activeVideoId = nav.mediaKind === "video" ? (nav.mediaId ?? null) : null;
    activeReadId = nav.mediaKind === "read" ? (nav.mediaId ?? null) : null;
    activeImageIndex = -1;
  } else {
    const viewParam = params.get("view");
    if (viewParam && VIEWS.some((v) => v.id === viewParam)) {
      activeView = viewParam;
    }
  }

  let data;
  try {
    data = await ctx.core.get("/api/media");
  } catch (err) {
    if (!ctx.live()) return;
    page.replaceChildren(
      el("p", "z-help", `Media could not load: ${err.message}.`),
    );
    return;
  }
  if (!ctx.live()) return;

  const musicData = data.music ?? { tracks: [], folders: [], truncated: false };
  const videos = data.videos ?? [];
  const reads = data.reads ?? [];
  const images = data.images ?? [];
  let state = data.state ?? { favourites: [], playlists: [], positions: [] };
  if (nav?.mediaKind === "image" && nav?.mediaId) {
    activeImageIndex = images.findIndex((im) => im.id === nav.mediaId);
  }

  const pushMediaHistory = (view, mediaKind = null, mediaId = null) => {
    const tail = mediaId
      ? `/${view}/${mediaId}`
      : view === "listen"
      ? ""
      : `/${view}`;
    ctx.pushHistory?.({
      address: `zenith://music${tail}`,
      place: "music",
      view,
      ...(mediaKind ? { mediaKind } : {}),
      ...(mediaId ? { mediaId } : {}),
    });
  };

  const playingId = player.current?.id;
  player.tracks = musicData.tracks;
  player.at = player.tracks.findIndex((t) => t.id === playingId);
  if (playingId && player.at < 0 && player.playing) player.audio.pause();

  const savePosition = (payload) => {
    ctx.core
      .post("/api/media/position", payload)
      .then((res) => {
        if (res?.state) state = res.state;
      })
      .catch(() => {});
  };
  player.onsaveposition = savePosition;

  // Clean up any previous animation/keyboard listeners when redrawing or leaving Media.
  const cleanups = [];
  const cleanupAll = () => {
    while (cleanups.length) {
      try {
        cleanups.pop()();
      } catch {
        // Ignore teardown noise.
      }
    }
  };
  activeCleanup = () => {
    cleanupAll();
    player.onchange = () => {};
    player.ontime = () => {};
  };

  // --- Single calm page head: title + 4-way inline view switcher (NO second top bar) ---
  const head = el("div", "zm-head");
  const titleWrap = el("div", "zm-head-text");
  const heading = el("h1", "zs-title zm-title", "Media");
  const subtitle = el(
    "p",
    "z-help zm-sub",
    `${musicData.tracks.length} tracks · ${videos.length} videos · ${reads.length} documents · ${images.length} pictures`,
  );
  titleWrap.append(heading, subtitle);

  const switcher = el("div", "zm-views");
  switcher.setAttribute("role", "tablist");
  switcher.setAttribute("aria-label", "Media views");
  const viewButtons = new Map();
  VIEWS.forEach((v, idx) => {
    const b = el("button", "zm-view-btn", v.label);
    b.type = "button";
    b.dataset.tip = v.label;
    if (v.tip) b.dataset.tipDetail = v.tip;
    b.setAttribute("role", "tab");
    b.setAttribute("aria-controls", "zm-body");
    b.dataset.view = v.id;
    b.addEventListener("click", () => {
      if (activeView === v.id) return;
      activeView = v.id;
      pushMediaHistory(v.id);
      renderView();
    });
    b.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      e.preventDefault();
      const next = VIEWS[
        (idx + (e.key === "ArrowRight" ? 1 : -1) + VIEWS.length) %
        VIEWS.length
      ];
      activeView = next.id;
      pushMediaHistory(next.id);
      renderView();
      viewButtons.get(next.id)?.focus();
    });
    switcher.append(b);
    viewButtons.set(v.id, b);
  });
  head.append(titleWrap, switcher);

  const body = el("div", "zm-body");
  body.id = "zm-body";
  page.replaceChildren(head, body);

  // Guarded Media keyboard shortcuts: never fire while locked, behind modal dialogs,
  // over roving chrome toolbars, or while typing.
  const onKey = (e) => {
    if (!body.isConnected) {
      cleanupAll();
      return;
    }
    if (
      e.defaultPrevented ||
      e.ctrlKey ||
      e.metaKey ||
      e.altKey ||
      document.documentElement.dataset.locked === "true" ||
      document.querySelector("dialog[open]") ||
      document.querySelector("z-shell")?.inert
    ) {
      return;
    }
    const active = document.activeElement;
    const tag = active?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (activeView === "listen" || activeView === "visualiser") {
      if (e.code === "Space" && tag !== "BUTTON") {
        e.preventDefault();
        if (data.plays) player.toggle();
      } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        if (
          active?.closest?.(
            'z-header, z-rail, .z-pane-strip, [role="tablist"], [role="menu"]',
          )
        ) {
          return;
        }
        e.preventDefault();
        player.skip(e.key === "ArrowRight" ? 10 : -10);
      } else if (e.key.toLowerCase() === "m") {
        player.audio.muted = !player.audio.muted;
        player.onchange();
      }
    }
  };
  document.addEventListener("keydown", onKey);
  cleanups.push(() => document.removeEventListener("keydown", onKey));

  const favSet = () => new Set(state.favourites ?? []);

  async function toggleFavourite(id) {
    try {
      const res = await ctx.core.post("/api/media/favourite", { id });
      if (!ctx.live() || !body.isConnected) return;
      if (res?.state) state = res.state;
      renderView();
    } catch (err) {
      if (ctx.live()) {
        ctx.say(`Could not update favourite: ${err.message}`, { error: true });
      }
    }
  }

  function buildSoundGate(noteText) {
    const gate = el("div", "zs-gate zm-gate");
    gate.append(el("p", "z-help", noteText));
    const full = el("button", "z-btn z-btn-secondary", "Set Sound to Full");
    full.type = "button";
    full.addEventListener("click", () => {
      full.disabled = true;
      ctx.settings.commit("sound.level", "full");
    });
    gate.append(full);
    return gate;
  }

  // --- VIEW 1: LISTEN ---
  function renderListen() {
    const knownIds = new Set([
      ...musicData.tracks.map((t) => t.id),
      ...videos.map((v) => v.id),
    ]);
    const resumeList = activePositions(state.positions, knownIds).slice(0, 6);

    // Now Playing / Player card
    const nowCard = el("section", "zs-section zm-card zm-player-card");
    nowCard.id = "media-player";
    const nowHead = el("div", "zm-card-head");
    const nowTitle = el("h2", "zs-heading zm-card-title", "Player");
    const nowBadge = el("span", "z-meta zm-pill-meta");
    nowHead.append(nowTitle, nowBadge);

    const trackLine = el("p", "zm-now-title");
    const trackSub = el("p", "z-meta zm-now-sub");

    const seekRow = el("div", "zm-seek");
    const curTime = el("span", "z-meta zm-time", "0:00");
    const seekInput = document.createElement("input");
    seekInput.type = "range";
    seekInput.className = "zm-slider";
    seekInput.min = "0";
    seekInput.max = "100";
    seekInput.value = "0";
    seekInput.setAttribute("aria-label", "Track position");
    seekInput.addEventListener("input", () => {
      if (Number.isFinite(player.audio.duration) && player.audio.duration > 0) {
        player.audio.currentTime = (Number(seekInput.value) / 100) *
          player.audio.duration;
      }
    });
    const totTime = el("span", "z-meta zm-time", "0:00");
    seekRow.append(curTime, seekInput, totTime);

    const controls = el("div", "zm-controls");
    const playBtn = el("button", "z-btn z-btn-primary");
    playBtn.type = "button";
    const prevBtn = el("button", "z-btn z-btn-secondary", "Prev");
    prevBtn.type = "button";
    const nextBtn = el("button", "z-btn z-btn-secondary");
    nextBtn.type = "button";
    nextBtn.innerHTML = `${icon("next", { size: 16 })}<span>Next</span>`;
    const back15 = el("button", "z-btn z-btn-secondary", "-15s");
    back15.type = "button";
    const fwd30 = el("button", "z-btn z-btn-secondary", "+30s");
    fwd30.type = "button";
    const shufBtn = el("button", "z-btn z-btn-secondary", "Shuffle");
    shufBtn.type = "button";
    const repBtn = el("button", "z-btn z-btn-secondary");
    repBtn.type = "button";
    const speedBtn = el("button", "z-btn z-btn-secondary");
    speedBtn.type = "button";
    const favBtn = el("button", "z-btn z-btn-secondary");
    favBtn.type = "button";

    const volWrap = el("div", "zm-vol");
    const muteBtn = el("button", "z-btn z-btn-secondary");
    muteBtn.type = "button";
    const volSlider = document.createElement("input");
    volSlider.type = "range";
    volSlider.className = "zm-slider zm-vol-slider";
    volSlider.min = "0";
    volSlider.max = "100";
    volSlider.value = String(Math.round(player.audio.volume * 100));
    volSlider.setAttribute("aria-label", "Volume");
    volSlider.addEventListener("input", () => {
      player.audio.volume = Number(volSlider.value) / 100;
      if (player.audio.volume > 0 && player.audio.muted) {
        player.audio.muted = false;
      }
      drawPlayer();
    });
    volWrap.append(muteBtn, volSlider);

    controls.append(
      playBtn,
      prevBtn,
      nextBtn,
      back15,
      fwd30,
      shufBtn,
      repBtn,
      speedBtn,
      favBtn,
      volWrap,
    );

    nowCard.append(nowHead, trackLine, trackSub, seekRow, controls);

    if (!data.plays) {
      trackLine.hidden = true;
      trackSub.hidden = true;
      seekRow.hidden = true;
      controls.hidden = true;
      nowCard.append(
        buildSoundGate(
          `Sound is ${
            LEVEL_WORDS[data.level] ?? data.level
          }. Music plays only at Full.`,
        ),
      );
    }

    const drawTime = () => {
      const cur = Number(player.audio.currentTime) || 0;
      const dur = Number(player.audio.duration) || 0;
      curTime.textContent = formatTime(cur);
      totTime.textContent = formatTime(dur);
      if (dur > 0 && document.activeElement !== seekInput) {
        seekInput.value = String(Math.min(100, (cur / dur) * 100));
      } else if (dur <= 0) {
        seekInput.value = "0";
      }
    };

    const drawPlayer = () => {
      const t = player.current;
      const favs = favSet();
      nowTitle.textContent = t && player.playing ? "Now playing" : "Player";
      nowBadge.textContent = `${
        REPEAT_LABELS[player.repeat]
      } · ${player.rate}x`;
      trackLine.textContent = t
        ? trackTitle(t.title)
        : data.plays
        ? "Nothing playing yet. Pick a track below."
        : "Nothing is playing.";
      trackSub.textContent = t ? `${trackWhere(t)} · ${t.type}` : "";
      playBtn.innerHTML = player.playing
        ? `${icon("pause", { size: 16 })}<span>Pause</span>`
        : `${icon("play", { size: 16 })}<span>Play</span>`;
      const off = !data.plays || !player.tracks.length;
      playBtn.disabled = off;
      prevBtn.disabled = off;
      nextBtn.disabled = off;
      back15.disabled = off || !t;
      fwd30.disabled = off || !t;
      shufBtn.setAttribute("aria-pressed", String(player.shuffle));
      shufBtn.classList.toggle("is-on", player.shuffle);
      repBtn.textContent = REPEAT_LABELS[player.repeat];
      speedBtn.textContent = `${player.rate}x`;
      favBtn.disabled = !t;
      const isFav = Boolean(t && favs.has(t.id));
      favBtn.textContent = isFav ? "Favourited" : "Favourite";
      favBtn.setAttribute("aria-pressed", String(isFav));
      favBtn.classList.toggle("is-on", isFav);
      muteBtn.textContent = player.audio.muted ? "Unmute" : "Mute";
      volSlider.value = String(
        player.audio.muted ? 0 : Math.round(player.audio.volume * 100),
      );
      for (const b of body.querySelectorAll(".zs-track")) {
        const mine = t?.id === b.dataset.track;
        b.setAttribute("aria-current", String(mine));
        b.dataset.playing = String(mine && player.playing);
      }
      drawTime();
    };

    playBtn.addEventListener("click", () => player.toggle());
    prevBtn.addEventListener("click", () => player.prev());
    nextBtn.addEventListener("click", () => player.next({ manual: true }));
    back15.addEventListener("click", () => player.skip(-15));
    fwd30.addEventListener("click", () => player.skip(30));
    shufBtn.addEventListener("click", () => player.toggleShuffle());
    repBtn.addEventListener("click", () => player.cycleRepeat());
    speedBtn.addEventListener("click", () => {
      const idx = SPEEDS.indexOf(player.rate);
      player.setRate(SPEEDS[(idx + 1) % SPEEDS.length]);
    });
    favBtn.addEventListener("click", () => {
      if (player.current) toggleFavourite(player.current.id);
    });
    muteBtn.addEventListener("click", () => {
      player.audio.muted = !player.audio.muted;
      drawPlayer();
    });
    player.onchange = drawPlayer;
    player.ontime = drawTime;

    // Carry on section (saved resume positions)
    const carrySec = el("section", "zs-section zm-carry");
    carrySec.id = "media-continue";
    carrySec.hidden = !resumeList.length;
    carrySec.append(el("h2", "zs-heading", "Carry on"));
    const carryRow = el("div", "zm-chips");
    for (const pos of resumeList) {
      const btn = el(
        "button",
        "zm-chip",
        `${trackTitle(pos.title)} · ${formatTime(pos.seconds)}`,
      );
      btn.type = "button";
      btn.addEventListener("click", () => {
        if (pos.kind === "video") {
          activeVideoId = pos.id;
          activeView = "watch";
          pushMediaHistory("watch", "video", pos.id);
          renderView();
        } else if (data.plays) {
          player.setQueue(musicData.tracks);
          player.play(pos.id, { seek: pos.seconds });
        } else {
          ctx.say("Set Sound to Full to resume audio");
        }
      });
      carryRow.append(btn);
    }
    carrySec.append(carryRow);

    // Collections & Playlists bar
    const colSec = el("section", "zs-section");
    colSec.id = "media-playlists";
    const colHead = el("div", "zm-card-head");
    colHead.append(el("h2", "zs-heading", "Playlists"));
    const newPlBtn = el("button", "zs-link", "+ New playlist");
    newPlBtn.type = "button";
    colHead.append(newPlBtn);

    const plForm = el("form", "zm-inline-form");
    plForm.hidden = true;
    const plInput = document.createElement("input");
    plInput.type = "text";
    plInput.className = "z-input";
    plInput.placeholder = "Playlist name";
    plInput.maxLength = 64;
    const plSave = el("button", "z-btn z-btn-primary", "Create");
    plSave.type = "submit";
    const plCancel = el("button", "z-btn z-btn-secondary", "Cancel");
    plCancel.type = "button";
    plCancel.addEventListener("click", () => {
      plForm.hidden = true;
      plInput.value = "";
    });
    plForm.append(plInput, plSave, plCancel);
    newPlBtn.addEventListener("click", () => {
      plForm.hidden = !plForm.hidden;
      if (!plForm.hidden) plInput.focus();
    });
    plForm.addEventListener("submit", async (e) => {
      e.preventDefault();
      const name = plInput.value.trim();
      if (!name) return;
      try {
        const res = await ctx.core.post("/api/media/playlist", { name });
        if (!ctx.live() || !body.isConnected) return;
        if (res?.state) state = res.state;
        activeCollection = res?.id ?? "all";
        plInput.value = "";
        plForm.hidden = true;
        ctx.say(`Created playlist "${name}"`);
        renderView();
      } catch (err) {
        if (ctx.live()) {
          ctx.say(`Could not create playlist: ${err.message}`, { error: true });
        }
      }
    });

    const chips = el("div", "zm-chips");
    const addChip = (id, label, deletable = false) => {
      const wrap = el("span", "zm-chip-wrap");
      const b = el("button", "zm-chip", label);
      b.type = "button";
      b.classList.toggle("is-on", activeCollection === id);
      b.setAttribute("aria-pressed", String(activeCollection === id));
      b.addEventListener("click", () => {
        activeCollection = id;
        renderView();
      });
      wrap.append(b);
      if (deletable && activeCollection === id) {
        const del = el("button", "zm-chip-del", "Remove");
        del.type = "button";
        del.addEventListener("click", async () => {
          try {
            const res = await ctx.core.post("/api/media/playlist/delete", {
              id,
            });
            if (!ctx.live() || !body.isConnected) return;
            if (res?.state) state = res.state;
            activeCollection = "all";
            ctx.say("Playlist removed");
            renderView();
          } catch (err) {
            if (ctx.live()) {
              ctx.say(`Could not remove playlist: ${err.message}`, {
                error: true,
              });
            }
          }
        });
        wrap.append(del);
      }
      chips.append(wrap);
    };
    addChip("all", `All (${musicData.tracks.length})`);
    addChip("favourites", `Favourites (${favSet().size})`);
    for (const pl of state.playlists ?? []) {
      addChip(pl.id, `${pl.name} (${pl.items?.length ?? 0})`, true);
    }
    colSec.append(colHead, plForm, chips);

    // Tracks section
    const tracksSec = el("section", "zs-section");
    tracksSec.id = "music-tracks";
    tracksSec.append(el("h2", "zs-heading", "Tracks"));
    const missing = el("p", "z-help zs-none");
    missing.hidden = true;

    let query = "";
    if (musicData.tracks.length >= FILTER_FROM) {
      const { box, input } = filterBox("Filter tracks", () => {
        query = input.value;
        drawTracks();
      });
      box.classList.add("zs-track-filter");
      tracksSec.append(box, missing);
    }
    const tl = el("ul", "zs-list zs-grid-list zs-track-list");
    tracksSec.append(tl);

    const drawTracks = () => {
      const favs = favSet();
      const shown = tracksInCollection(musicData.tracks, {
        collection: activeCollection,
        favourites: state.favourites,
        playlists: state.playlists,
        query,
      });
      tl.replaceChildren();
      for (const t of shown) {
        const li = el("li", "zm-track-item");
        li.dataset.track = t.id;
        const b = el("button", "zs-track");
        b.type = "button";
        b.dataset.track = t.id;
        b.disabled = !data.plays;
        if (!data.plays) {
          b.title = `Sound is ${
            LEVEL_WORDS[data.level] ?? data.level
          } — set Sound level to Full to play`;
        }
        const glyph = el("span", "zs-track-glyph");
        glyph.setAttribute("aria-hidden", "true");
        glyph.innerHTML = icon("play", { size: 16 }) +
          icon("pause", { size: 16 });
        b.append(
          glyph,
          el("span", "zs-row-text", trackTitle(t.title)),
          el("span", "z-meta", trackWhere(t)),
        );
        b.addEventListener("click", () => {
          player.setQueue(shown);
          player.play(t.id);
        });

        const actWrap = el("span", "zm-track-acts");
        const fbtn = el(
          "button",
          "zm-mini-btn",
          favs.has(t.id) ? "★" : "☆",
        );
        fbtn.type = "button";
        fbtn.setAttribute(
          "aria-label",
          `${favs.has(t.id) ? "Remove" : "Add"} ${
            trackTitle(t.title)
          } favourite`,
        );
        fbtn.classList.toggle("is-on", favs.has(t.id));
        fbtn.addEventListener("click", () => toggleFavourite(t.id));
        actWrap.append(fbtn);

        if ((state.playlists ?? []).length > 0) {
          const inActivePl = activeCollection !== "all" &&
            activeCollection !== "favourites";
          const plBtn = el(
            "button",
            "zm-mini-btn",
            inActivePl ? "−" : "+",
          );
          plBtn.type = "button";
          plBtn.title = inActivePl
            ? "Remove from this playlist"
            : state.playlists.length === 1
            ? `Add to ${state.playlists[0].name}`
            : "Add to a playlist";
          plBtn.setAttribute("aria-label", plBtn.title);
          const editPlaylist = async (playlistId, playlistName, action) => {
            try {
              const res = await ctx.core.post("/api/media/playlist/item", {
                playlistId,
                itemId: t.id,
                action,
              });
              if (!ctx.live() || !body.isConnected) return;
              if (res?.state) state = res.state;
              ctx.say(
                action === "remove"
                  ? "Removed from playlist"
                  : `Added to ${playlistName}`,
              );
              renderView();
            } catch (err) {
              if (ctx.live()) {
                ctx.say(`Playlist update failed: ${err.message}`, {
                  error: true,
                });
              }
            }
          };
          plBtn.addEventListener("click", () => {
            if (inActivePl) {
              editPlaylist(activeCollection, "", "remove");
            } else if (state.playlists.length === 1) {
              editPlaylist(
                state.playlists[0].id,
                state.playlists[0].name,
                "add",
              );
            } else {
              openMenu(
                plBtn,
                state.playlists.map((pl) => ({
                  label: pl.name,
                  detail: `${pl.items?.length ?? 0} tracks`,
                  run: () => editPlaylist(pl.id, pl.name, "add"),
                })),
                { label: "Choose playlist" },
              );
            }
          });
          actWrap.append(plBtn);
        }

        li.append(b, actWrap);
        tl.append(li);
      }
      missing.hidden = shown.length > 0 || !musicData.tracks.length;
      if (!shown.length && musicData.tracks.length) {
        missing.textContent = query.trim()
          ? `No tracks match "${query.trim()}".`
          : "No tracks in this collection yet.";
      }
      flow();
      drawPlayer();
    };

    const flow = () => {
      const css = getComputedStyle(tl);
      const gap = parseFloat(css.columnGap) || 0;
      const min = parseFloat(css.getPropertyValue("--zs-col-min")) || 1;
      const cols = Math.floor((tl.clientWidth + gap) / (min + gap));
      tl.style.setProperty(
        "--zs-track-rows",
        String(Math.max(1, Math.ceil(tl.children.length / Math.max(1, cols)))),
      );
    };
    const ro = new ResizeObserver(flow);
    ro.observe(tl);
    cleanups.push(() => ro.disconnect());

    if (!musicData.tracks.length) {
      tracksSec.append(
        el("p", "z-help", "No sound files in your music folders yet."),
      );
    }
    if (musicData.truncated) {
      tracksSec.append(
        el("p", "z-help", "There are more files than Zenith lists at once."),
      );
    }

    // Folders section
    const folders = el("section", "zs-section");
    folders.id = "music-folders";
    folders.append(el("h2", "zs-heading", "Music folders"));
    const fl = el("ul", "zs-list");
    for (const f of musicData.folders) {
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

    body.replaceChildren(nowCard, carrySec, colSec, tracksSec, folders);
    drawTracks();
  }

  // --- VIEW 2: VISUALISER ---
  function renderVisualiser() {
    const sec = el("section", "zs-section zm-card zm-viz-card");
    sec.id = "media-visualiser";
    const top = el("div", "zm-card-head");
    top.append(el("h2", "zs-heading", "Audio visualiser"));
    const styleBar = el("div", "zm-chips");
    for (const st of VIZ_STYLES) {
      const b = el("button", "zm-chip", st.label);
      b.type = "button";
      b.classList.toggle("is-on", activeVizStyle === st.id);
      b.setAttribute("aria-pressed", String(activeVizStyle === st.id));
      b.addEventListener("click", () => {
        activeVizStyle = st.id;
        renderView();
      });
      styleBar.append(b);
    }
    top.append(styleBar);

    const canvas = document.createElement("canvas");
    canvas.className = "zm-viz-canvas";
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", "Live audio visualiser");

    const foot = el("div", "zm-controls");
    const playBtn = el("button", "z-btn z-btn-primary");
    playBtn.type = "button";
    const prevBtn = el("button", "z-btn z-btn-secondary", "Prev");
    prevBtn.type = "button";
    const nextBtn = el("button", "z-btn z-btn-secondary", "Next");
    nextBtn.type = "button";
    const info = el("span", "z-meta zm-viz-info");
    foot.append(playBtn, prevBtn, nextBtn, info);

    sec.append(top, canvas, foot);
    if (!data.plays) {
      sec.append(
        buildSoundGate(
          `Sound is ${
            LEVEL_WORDS[data.level] ?? data.level
          }. Set Sound to Full to play and visualise audio.`,
        ),
      );
    }
    body.replaceChildren(sec);

    let raf = 0;
    const drawFrame = () => {
      raf = 0;
      if (!canvas.isConnected) return;
      const dpr = Math.min(2, globalThis.devicePixelRatio || 1);
      const rect = canvas.getBoundingClientRect();
      const w = Math.max(320, Math.floor(rect.width));
      const h = Math.max(200, Math.floor(rect.height));
      if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
        canvas.width = w * dpr;
        canvas.height = h * dpr;
      }
      const c = canvas.getContext("2d");
      if (!c) return;
      c.save();
      c.scale(dpr, dpr);
      const cs = getComputedStyle(document.documentElement);
      const accent = cs.getPropertyValue("--z-accent").trim() || "#4a8ef7";
      const bg = cs.getPropertyValue("--z-surface-2").trim() || "#161b22";
      const muted = cs.getPropertyValue("--z-ink-2").trim() || "#8b949e";
      c.fillStyle = bg;
      c.fillRect(0, 0, w, h);

      const motion = ctx.settings.get("look.motion");
      const systemReduced = motion === "system" &&
        Boolean(
          globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches,
        );
      const lowMotion = motion === "off" || motion === "calm" || systemReduced;
      const analyser = player.playing ? player.ensureAnalyser() : null;
      const bins = 48;
      const values = new Uint8Array(
        analyser ? analyser.frequencyBinCount : bins,
      );
      if (analyser && player.playing) {
        if (activeVizStyle === "wave") analyser.getByteTimeDomainData(values);
        else analyser.getByteFrequencyData(values);
      }

      if (!player.playing) {
        // Calm idle horizon line — 0% CPU loop stopped.
        c.strokeStyle = muted;
        c.globalAlpha = 0.45;
        c.lineWidth = 2;
        c.beginPath();
        c.moveTo(24, h / 2);
        c.lineTo(w - 24, h / 2);
        c.stroke();
        c.globalAlpha = 0.85;
        c.fillStyle = muted;
        c.font = "14px system-ui, sans-serif";
        c.textAlign = "center";
        c.fillText(
          "Paused — zero idle CPU. Press Play to visualise.",
          w / 2,
          h / 2 - 14,
        );
      } else if (activeVizStyle === "wave") {
        c.strokeStyle = accent;
        c.lineWidth = 2.5;
        c.beginPath();
        const n = values.length;
        for (let i = 0; i < n; i++) {
          const x = 16 + ((w - 32) * i) / Math.max(1, n - 1);
          const v = (values[i] - 128) / 128;
          const y = h / 2 + v * (h * 0.36);
          if (i === 0) c.moveTo(x, y);
          else c.lineTo(x, y);
        }
        c.stroke();
      } else if (activeVizStyle === "halo") {
        const cx = w / 2;
        const cy = h / 2;
        const baseR = Math.min(w, h) * 0.24;
        const count = Math.min(48, values.length);
        c.strokeStyle = accent;
        c.lineWidth = 3;
        for (let i = 0; i < count; i++) {
          const ang = (i / count) * Math.PI * 2 - Math.PI / 2;
          const mag = (values[i] / 255) * (Math.min(w, h) * 0.2);
          c.beginPath();
          c.moveTo(cx + Math.cos(ang) * baseR, cy + Math.sin(ang) * baseR);
          c.lineTo(
            cx + Math.cos(ang) * (baseR + 6 + mag),
            cy + Math.sin(ang) * (baseR + 6 + mag),
          );
          c.stroke();
        }
      } else {
        const count = Math.min(40, values.length);
        const gap = 6;
        const barW = Math.max(4, (w - 32 - gap * (count - 1)) / count);
        c.fillStyle = accent;
        for (let i = 0; i < count; i++) {
          const norm = Math.max(0.05, values[i] / 255);
          const bh = norm * (h - 36);
          const x = 16 + i * (barW + gap);
          const y = h - 18 - bh;
          c.beginPath();
          c.roundRect?.(x, y, barW, bh, 4) ?? c.rect(x, y, barW, bh);
          c.fill();
        }
      }
      c.restore();

      if (player.playing && !document.hidden && !lowMotion) {
        raf = requestAnimationFrame(drawFrame);
      }
    };

    const syncViz = () => {
      const t = player.current;
      playBtn.innerHTML = player.playing
        ? `${icon("pause", { size: 16 })}<span>Pause</span>`
        : `${icon("play", { size: 16 })}<span>Play</span>`;
      const off = !data.plays || !player.tracks.length;
      playBtn.disabled = off;
      prevBtn.disabled = off;
      nextBtn.disabled = off;
      info.textContent = t
        ? `${trackTitle(t.title)} · ${trackWhere(t)}`
        : "Pick a track or press Play";
      if (raf) cancelAnimationFrame(raf);
      drawFrame();
    };
    playBtn.addEventListener("click", () => {
      player.ensureAnalyser();
      player.toggle();
    });
    prevBtn.addEventListener("click", () => player.prev());
    nextBtn.addEventListener("click", () => player.next({ manual: true }));
    player.onchange = syncViz;
    player.ontime = () => {};
    const onVis = () => {
      if (!document.hidden && player.playing && !raf) drawFrame();
    };
    document.addEventListener("visibilitychange", onVis);
    cleanups.push(() => {
      document.removeEventListener("visibilitychange", onVis);
      if (raf) cancelAnimationFrame(raf);
    });
    syncViz();
  }

  // --- VIEW 3: WATCH ---
  function renderWatch() {
    const wrap = el("div", "zm-stack");
    const activeVid = videos.find((v) => v.id === activeVideoId) ?? null;

    if (activeVid) {
      const theatre = el("section", "zs-section zm-card zm-theatre");
      theatre.id = "media-theatre";
      const thHead = el("div", "zm-card-head");
      thHead.append(
        el("h2", "zs-heading zm-card-title", trackTitle(activeVid.title)),
      );
      const closeBtn = el("button", "z-btn z-btn-secondary", "Close video");
      closeBtn.type = "button";
      closeBtn.addEventListener("click", () => {
        activeVideoId = null;
        pushMediaHistory("watch");
        renderView();
      });
      thHead.append(closeBtn);

      const vidEl = document.createElement("video");
      vidEl.className = "zm-video";
      vidEl.controls = true;
      vidEl.preload = "metadata";
      vidEl.muted = !data.plays;
      // Enforce Zenith's Sound level gate even if native video controls try to unmute.
      vidEl.addEventListener("volumechange", () => {
        if (ctx.settings.get("sound.level") !== "full" && !vidEl.muted) {
          vidEl.muted = true;
          ctx.say("Sound is below Full; set Sound to Full for video audio");
        }
      });
      vidEl.src = `/api/media/stream/${encodeURIComponent(activeVid.id)}`;
      const savedPos = (state.positions ?? []).find(
        (p) => p.id === activeVid.id,
      );
      if (savedPos?.seconds > 1) {
        vidEl.addEventListener(
          "loadedmetadata",
          () => {
            if (Number.isFinite(vidEl.duration)) {
              vidEl.currentTime = Math.min(
                savedPos.seconds,
                Math.max(0, vidEl.duration - 2),
              );
            }
          },
          { once: true },
        );
      }
      let lastSave = 0;
      const reportVid = (clear) =>
        savePosition({
          id: activeVid.id,
          kind: "video",
          title: trackTitle(activeVid.title),
          seconds: Number(vidEl.currentTime) || 0,
          duration: Number.isFinite(vidEl.duration) ? vidEl.duration : 0,
          clear,
        });
      vidEl.addEventListener("timeupdate", () => {
        const now = Date.now();
        if (!vidEl.paused && now - lastSave > 5000) {
          lastSave = now;
          reportVid(false);
        }
      });
      vidEl.addEventListener("pause", () => reportVid(false));
      vidEl.addEventListener("ended", () => reportVid(true));

      const bar = el("div", "zm-controls");
      for (const sp of SPEEDS) {
        const b = el("button", "zm-chip", `${sp}x`);
        b.type = "button";
        b.classList.toggle("is-on", sp === 1);
        b.setAttribute("aria-pressed", String(sp === 1));
        b.addEventListener("click", () => {
          vidEl.playbackRate = sp;
          for (const sib of bar.querySelectorAll(".zm-chip")) {
            const on = sib === b;
            sib.classList.toggle("is-on", on);
            sib.setAttribute("aria-pressed", String(on));
          }
        });
        bar.append(b);
      }
      if (!data.plays) {
        bar.append(
          el("span", "z-meta", "Muted because Sound is below Full"),
        );
      }
      theatre.append(thHead, vidEl, bar);
      wrap.append(theatre);
    }

    const listSec = el("section", "zs-section");
    listSec.id = "media-videos";
    listSec.append(el("h2", "zs-heading", `Videos (${videos.length})`));
    const grid = el("ul", "zs-list zs-grid-list");
    let vq = "";
    if (videos.length >= FILTER_FROM) {
      const { box, input } = filterBox("Filter videos", () => {
        vq = input.value;
        drawVideos();
      });
      box.classList.add("zs-track-filter");
      listSec.append(box);
    }
    const empty = el(
      "p",
      "z-help",
      "No local videos found in ~/Videos or ~/Music.",
    );
    empty.hidden = videos.length > 0;
    listSec.append(empty, grid);

    const drawVideos = () => {
      const shown = filterMediaItems(videos, vq);
      grid.replaceChildren();
      for (const v of shown) {
        const li = el("li", "zs-row zm-media-row");
        const main = el("span", "zs-row-main");
        main.append(
          el("span", "zs-row-text", trackTitle(v.title)),
          el(
            "span",
            "z-meta",
            `${trackWhere(v)} · ${v.ext.toUpperCase()} · ${formatSize(v.size)}`,
          ),
        );
        const btn = el("button", "z-btn zs-row-btn", "Watch");
        btn.type = "button";
        btn.addEventListener("click", () => {
          activeVideoId = v.id;
          pushMediaHistory("watch", "video", v.id);
          renderView();
        });
        li.append(main, btn);
        grid.append(li);
      }
    };
    drawVideos();
    wrap.append(listSec);
    body.replaceChildren(wrap);
  }

  // --- VIEW 4: READ & LOOK ---
  function renderReadLook() {
    const wrap = el("div", "zm-stack");
    const activeDoc = reads.find((r) => r.id === activeReadId) ?? null;

    if (activeDoc) {
      const reader = el("section", "zs-section zm-card zm-reader");
      reader.id = "media-reader";
      const rHead = el("div", "zm-card-head");
      rHead.append(el("h2", "zs-heading zm-card-title", activeDoc.title));
      const rActs = el("div", "zm-controls");
      if (activeDoc.ext !== "pdf") {
        for (const sz of [100, 120, 140]) {
          const b = el("button", "zm-chip", `${sz}%`);
          b.type = "button";
          b.classList.toggle("is-on", readerScale === sz);
          b.setAttribute("aria-pressed", String(readerScale === sz));
          b.addEventListener("click", () => {
            readerScale = sz;
            renderView();
          });
          rActs.append(b);
        }
      } else {
        const ext = el("a", "z-btn z-btn-secondary", "Open PDF tab");
        const fullRawName = (activeDoc.title || "document")
          .trim()
          .replace(/[^A-Za-z0-9._-]+/g, "-")
          .replace(/^-+|-+$/g, "") || "document";
        const fullPdfName = fullRawName.toLowerCase().endsWith(".pdf")
          ? fullRawName
          : `${fullRawName}.pdf`;
        ext.href = `/api/media/stream/${encodeURIComponent(activeDoc.id)}/${
          encodeURIComponent(fullPdfName)
        }`;
        ext.target = "_blank";
        ext.rel = "noopener";
        rActs.append(ext);
      }
      const close = el("button", "z-btn z-btn-secondary", "Close");
      close.type = "button";
      close.addEventListener("click", () => {
        activeReadId = null;
        pushMediaHistory("read");
        renderView();
      });
      rActs.append(close);
      rHead.append(rActs);
      reader.append(rHead);

      if (activeDoc.ext === "pdf") {
        const frame = document.createElement("iframe");
        frame.className = "zm-pdf-frame";
        frame.title = activeDoc.title;
        const previewName = pdfPreviewFilename(activeDoc.title, 28, {
          stripStamp: false,
        });
        frame.src = `/api/media/stream/${encodeURIComponent(activeDoc.id)}/${
          encodeURIComponent(previewName)
        }#navpanes=0&view=FitH`;
        reader.append(frame);
      } else {
        const pre = el("pre", "zm-doc-text", "Loading...");
        pre.style.fontSize = `${readerScale}%`;
        reader.append(pre);
        fetch(`/api/media/stream/${encodeURIComponent(activeDoc.id)}`, {
          credentials: "same-origin",
        })
          .then((
            r,
          ) => (r.ok ? r.text() : Promise.reject(new Error(r.statusText))))
          .then((text) => {
            if (pre.isConnected) pre.textContent = text;
          })
          .catch((err) => {
            if (pre.isConnected) {
              pre.textContent = `Could not read file: ${err.message}`;
            }
          });
      }
      wrap.append(reader);
    }

    if (activeImageIndex >= 0 && images[activeImageIndex]) {
      const img = images[activeImageIndex];
      const box = el("section", "zs-section zm-card zm-lightbox");
      box.id = "media-lightbox";
      const lHead = el("div", "zm-card-head");
      lHead.append(
        el(
          "h2",
          "zs-heading zm-card-title",
          `${img.title} (${activeImageIndex + 1} of ${images.length})`,
        ),
      );
      const lActs = el("div", "zm-controls");
      const prev = el("button", "z-btn z-btn-secondary", "Prev");
      prev.type = "button";
      prev.addEventListener("click", () => {
        activeImageIndex = (activeImageIndex - 1 + images.length) %
          images.length;
        pushMediaHistory("read", "image", images[activeImageIndex].id);
        renderView();
      });
      const next = el("button", "z-btn z-btn-secondary", "Next");
      next.type = "button";
      next.addEventListener("click", () => {
        activeImageIndex = (activeImageIndex + 1) % images.length;
        pushMediaHistory("read", "image", images[activeImageIndex].id);
        renderView();
      });
      const close = el("button", "z-btn z-btn-secondary", "Close");
      close.type = "button";
      close.addEventListener("click", () => {
        activeImageIndex = -1;
        pushMediaHistory("read");
        renderView();
      });
      lActs.append(prev, next, close);
      lHead.append(lActs);
      const pic = document.createElement("img");
      pic.className = "zm-lightbox-img";
      pic.alt = img.title;
      pic.src = `/api/media/stream/${encodeURIComponent(img.id)}`;
      box.append(
        lHead,
        pic,
        el("p", "z-meta", `${trackWhere(img)} · ${formatSize(img.size)}`),
      );
      wrap.append(box);
    }

    let rlQuery = "";
    const filterRow = el("div", "zs-toolbar");
    if (reads.length + images.length >= FILTER_FROM) {
      const { box, input } = filterBox("Filter documents and pictures", () => {
        rlQuery = input.value;
        drawReadAndPics();
      });
      filterRow.append(box);
      wrap.append(filterRow);
    }

    const docsSec = el("section", "zs-section");
    docsSec.id = "media-docs";
    const docsHead = el("h2", "zs-heading", `Documents (${reads.length})`);
    const dl = el("ul", "zs-list zs-grid-list");
    const docsNote = el("p", "z-help");
    docsSec.append(docsHead, dl, docsNote);

    const picsSec = el("section", "zs-section");
    picsSec.id = "media-pictures";
    const picsHead = el("h2", "zs-heading", `Pictures (${images.length})`);
    const pgrid = el("div", "zm-pic-grid");
    const picsNote = el("p", "z-help");
    picsSec.append(picsHead, pgrid, picsNote);

    const drawReadAndPics = () => {
      const matchedDocs = filterMediaItems(reads, rlQuery);
      docsHead.textContent = `Documents (${matchedDocs.length})`;
      dl.replaceChildren();
      for (const d of matchedDocs.slice(0, 60)) {
        const li = el("li", "zs-row zm-media-row");
        const main = el("span", "zs-row-main");
        main.append(
          el("span", "zs-row-text", d.title),
          el(
            "span",
            "z-meta",
            `${trackWhere(d)} · ${d.ext.toUpperCase()} · ${formatSize(d.size)}`,
          ),
        );
        const btn = el("button", "z-btn zs-row-btn", "Read");
        btn.type = "button";
        btn.addEventListener("click", () => {
          activeReadId = d.id;
          activeImageIndex = -1;
          pushMediaHistory("read", "read", d.id);
          renderView();
        });
        li.append(main, btn);
        dl.append(li);
      }
      if (!matchedDocs.length) {
        docsNote.hidden = false;
        docsNote.textContent = reads.length
          ? `No documents match "${rlQuery.trim()}".`
          : "No Markdown, text or PDF files found in ~/Documents.";
      } else if (matchedDocs.length > 60) {
        docsNote.hidden = false;
        docsNote.textContent =
          `Showing first 60 of ${matchedDocs.length} documents. Filter above to narrow.`;
      } else {
        docsNote.hidden = true;
      }

      const matchedPics = filterMediaItems(images, rlQuery);
      picsHead.textContent = `Pictures (${matchedPics.length})`;
      pgrid.replaceChildren();
      matchedPics.slice(0, 36).forEach((im) => {
        const realIdx = images.findIndex((x) => x.id === im.id);
        const card = el("button", "zm-pic-card");
        card.type = "button";
        const thumb = document.createElement("img");
        thumb.loading = "lazy";
        thumb.alt = im.title;
        thumb.src = `/api/media/stream/${encodeURIComponent(im.id)}`;
        card.append(thumb, el("span", "zm-pic-cap", im.title));
        card.addEventListener("click", () => {
          activeImageIndex = realIdx;
          activeReadId = null;
          pushMediaHistory("read", "image", im.id);
          renderView();
        });
        pgrid.append(card);
      });
      if (!matchedPics.length) {
        picsNote.hidden = false;
        picsNote.textContent = images.length
          ? `No pictures match "${rlQuery.trim()}".`
          : "No pictures found in ~/Pictures.";
      } else if (matchedPics.length > 36) {
        picsNote.hidden = false;
        picsNote.textContent =
          `Showing first 36 of ${matchedPics.length} pictures. Filter above to narrow.`;
      } else {
        picsNote.hidden = true;
      }
    };
    drawReadAndPics();

    wrap.append(docsSec, picsSec);
    body.replaceChildren(wrap);
  }

  function renderView() {
    cleanupAll();
    // Re-attach keyboard handler after cleanupAll clears view-specific hooks.
    document.addEventListener("keydown", onKey);
    cleanups.push(() => document.removeEventListener("keydown", onKey));
    for (const [id, b] of viewButtons) {
      const on = id === activeView;
      b.classList.toggle("is-on", on);
      b.setAttribute("aria-selected", String(on));
    }
    if (activeView === "visualiser") renderVisualiser();
    else if (activeView === "watch") renderWatch();
    else if (activeView === "read") renderReadLook();
    else renderListen();
    ctx.syncSections?.();
  }

  renderView();
}
