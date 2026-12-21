// Native Rust Arcade cabinet face (packages/zenith-apps/src/arcade.js).
// Four instant-play zero-dependency cabinet games styled with Zenith's --z-*
// OKLCH tokens, with high scores & undo persisted in crates/zenith-hub/src/arcade.rs.

import {
  badge,
  el,
  emptyState,
  formatRelativeTime,
  localIsoDate,
  statCard,
  viewTabs,
} from "./kit.js";

const VIEWS = [
  {
    id: "cabinet",
    label: "Play Cabinet",
    tip: "Play Snake, Orbit Breaker, 2048 & Pulse",
  },
  {
    id: "scores",
    label: "High Scores & Runs",
    tip: "Personal records and recent sessions",
  },
];

/** Slides and merges one 4-cell 2048 row to the left, returning `{ row, gained, moved }`. */
export function slide2048Row(row) {
  const nonZero = row.filter((n) => n > 0);
  const merged = [];
  let gained = 0;
  for (let i = 0; i < nonZero.length; i++) {
    if (i + 1 < nonZero.length && nonZero[i] === nonZero[i + 1]) {
      const val = nonZero[i] * 2;
      merged.push(val);
      gained += val;
      i++;
    } else {
      merged.push(nonZero[i]);
    }
  }
  while (merged.length < 4) merged.push(0);
  const moved = merged.some((v, idx) => v !== row[idx]);
  return { row: merged, gained, moved };
}

/** Advances Vector Snake one step on an `size x size` grid. */
export function stepSnake(snake, dir, food, size = 16) {
  const head = snake[0];
  const nx = head.x + dir.x;
  const ny = head.y + dir.y;
  if (nx < 0 || ny < 0 || nx >= size || ny >= size) {
    return { dead: true, ate: false, snake };
  }
  const ate = Boolean(food && nx === food.x && ny === food.y);
  const bodyToCheck = ate ? snake : snake.slice(0, -1);
  if (bodyToCheck.some((seg) => seg.x === nx && seg.y === ny)) {
    return { dead: true, ate: false, snake };
  }
  const next = [{ x: nx, y: ny }, ...snake];
  if (!ate) next.pop();
  return { dead: false, ate, snake: next };
}

/** Deterministic mulberry32 PRNG for daily arcade seeds (`[0, 1)`). */
export function createSeededRng(seed) {
  let s = (Number(seed || 1) >>> 0) || 1;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function readPalette() {
  const cs = getComputedStyle(document.documentElement);
  return {
    bg: cs.getPropertyValue("--z-surface-2").trim() || "#16181f",
    surface: cs.getPropertyValue("--z-surface").trim() || "#20232d",
    ink: cs.getPropertyValue("--z-ink").trim() || "#ebedf5",
    ink2: cs.getPropertyValue("--z-ink-2").trim() || "#98a0b3",
    accent: cs.getPropertyValue("--z-accent").trim() || "#4b83f2",
    edge: cs.getPropertyValue("--z-edge").trim() || "#343948",
  };
}

export async function mount(page, ctx) {
  const today = localIsoDate();
  const state = {
    view: "cabinet",
    selectedGame: "snake",
    data: { games: [], daily: {}, runs: [], counts: {}, canUndo: false },
  };

  let gameCleanup = null;
  const stopCurrentGame = () => {
    if (gameCleanup) {
      try {
        gameCleanup();
      } catch {
        // Ignore teardown errors.
      }
      gameCleanup = null;
    }
  };

  const root = el("div", "za-app zar-root");
  page.replaceChildren(root);

  try {
    state.data = await ctx.core.get(
      `/api/app/arcade?today=${encodeURIComponent(today)}`,
    );
    if (state.data.daily?.gameId) state.selectedGame = state.data.daily.gameId;
  } catch (err) {
    if (!ctx.live()) return;
    root.replaceChildren(
      emptyState("Arcade could not load", err?.message || "Unavailable"),
    );
    return;
  }
  if (!ctx.live()) return;

  const statsSlot = el("div", "za-stats");
  const menuListSlot = el("div", "za-list");

  function makeRng(isDaily) {
    if (!isDaily) return () => Math.random();
    return createSeededRng(state.data.daily?.seed || 1);
  }

  function formatChallengeDate(iso) {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(iso || ""));
    if (!m) return String(iso || "");
    const dt = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
    return dt.toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
      year: "numeric",
    });
  }

  function renderStatsInto(slot) {
    const counts = state.data.counts || {};
    slot.replaceChildren(
      statCard(
        "Cabinet games",
        counts.games || 4,
        "Ready to play offline",
      ),
      statCard(
        "Combined high score",
        `${counts.combinedBest || 0} pts`,
        `${counts.totalPlays || 0} total runs`,
      ),
      statCard(
        "Daily challenge",
        state.data.daily?.gameTitle || "Vector Snake",
        formatChallengeDate(today),
      ),
    );
  }

  function renderMenuInto(slot) {
    slot.replaceChildren();
    for (const g of state.data.games || []) {
      const row = el(
        "div",
        `za-row${g.id === state.selectedGame ? " zlb-hit is-active" : ""}`,
      );
      const main = el("div", "za-row-main");
      const top = el("div", "za-bar");
      top.append(el("strong", "za-row-title", g.title));
      if (g.isDaily) top.append(badge("Daily pick", "accent"));
      main.append(
        top,
        el(
          "span",
          "z-meta",
          `Best: ${g.highScore} pts · ${g.plays} ${
            g.plays === 1 ? "play" : "plays"
          }`,
        ),
      );
      const selected = g.id === state.selectedGame;
      const playBtn = el(
        "button",
        selected ? "z-btn zs-quiet-btn is-playing" : "z-btn zs-quiet-btn",
        selected ? "Playing" : "Select",
      );
      playBtn.type = "button";
      playBtn.setAttribute("aria-pressed", String(selected));
      playBtn.addEventListener("click", () => {
        state.selectedGame = g.id;
        draw();
      });
      row.append(main, playBtn);
      slot.append(row);
    }
  }

  async function post(sub, body, redraw = true) {
    try {
      const next = await ctx.core.post(
        `/api/app/arcade/${sub}?today=${encodeURIComponent(today)}`,
        body,
      );
      if (!ctx.live()) return null;
      state.data = next;
      if (next.what) ctx.say(next.what);
      if (redraw) {
        draw();
      } else {
        renderStatsInto(statsSlot);
        renderMenuInto(menuListSlot);
      }
      return next;
    } catch (err) {
      if (!ctx.live()) return null;
      ctx.say(err?.message || "Arcade action failed", { error: true });
      return null;
    }
  }

  function recordScore(gameId, score, level, startedMs) {
    if (score <= 0) return;
    const durationSec = Math.max(
      1,
      Math.round((Date.now() - startedMs) / 1000),
    );
    post("score", { gameId, score, level, durationSec }, false);
  }

  function isShortcutBlocked(e) {
    if (
      e.defaultPrevented ||
      e.altKey ||
      e.ctrlKey ||
      e.metaKey ||
      (e.shiftKey && String(e.key).startsWith("Arrow"))
    ) {
      return true;
    }
    if (document.querySelector("dialog[open], .z-menu, [data-locked='true']")) {
      return true;
    }
    const t = e.target;
    if (
      t &&
      (t.tagName === "INPUT" ||
        t.tagName === "TEXTAREA" ||
        t.tagName === "SELECT" ||
        t.isContentEditable)
    ) {
      return true;
    }
    if (
      t instanceof Element &&
      !root.contains(t) &&
      t !== document.body &&
      t !== document.documentElement
    ) {
      return true;
    }
    if (
      e.key === " " &&
      t?.closest?.("button, a, summary, [role='tab'], [role='menuitem']") &&
      !t.closest(".zar-stage")
    ) {
      return true;
    }
    return false;
  }

  function mountSnake(stage, hudScore, hudStatus, newRng) {
    let rand = newRng();
    const SIZE = 16;
    const canvas = el("canvas", "zar-canvas");
    canvas.width = 384;
    canvas.height = 384;
    const c2d = canvas.getContext("2d");

    let snake = [
      { x: 8, y: 8 },
      { x: 7, y: 8 },
      { x: 6, y: 8 },
    ];
    let dir = { x: 1, y: 0 };
    let queuedDir = { x: 1, y: 0 };
    let food = { x: 12, y: 8 };
    let score = 0;
    let level = 1;
    let started = false;
    let paused = true;
    let over = false;
    let startedAt = Date.now();
    let timerId = null;
    let playPauseBtn = null;

    function stopTick() {
      if (timerId) {
        clearInterval(timerId);
        timerId = null;
      }
    }

    function spawnFood() {
      for (let tries = 0; tries < 200; tries++) {
        const fx = Math.floor(rand() * SIZE);
        const fy = Math.floor(rand() * SIZE);
        if (!snake.some((s) => s.x === fx && s.y === fy)) {
          food = { x: fx, y: fy };
          return;
        }
      }
    }

    function paint() {
      const pal = readPalette();
      const cell = canvas.width / SIZE;
      c2d.fillStyle = pal.bg;
      c2d.fillRect(0, 0, canvas.width, canvas.height);

      c2d.strokeStyle = pal.edge;
      c2d.lineWidth = 0.5;
      for (let i = 1; i < SIZE; i++) {
        c2d.beginPath();
        c2d.moveTo(i * cell, 0);
        c2d.lineTo(i * cell, canvas.height);
        c2d.stroke();
        c2d.beginPath();
        c2d.moveTo(0, i * cell);
        c2d.lineTo(canvas.width, i * cell);
        c2d.stroke();
      }

      const fx = food.x * cell + cell / 2;
      const fy = food.y * cell + cell / 2;
      c2d.fillStyle = "#e05252";
      c2d.beginPath();
      c2d.arc(fx, fy, cell * 0.34, 0, Math.PI * 2);
      c2d.fill();
      c2d.fillStyle = "rgba(255, 255, 255, 0.42)";
      c2d.beginPath();
      c2d.arc(fx - cell * 0.1, fy - cell * 0.1, cell * 0.1, 0, Math.PI * 2);
      c2d.fill();

      snake.forEach((seg, idx) => {
        c2d.fillStyle = idx === 0 ? pal.accent : pal.ink;
        const pad = idx === 0 ? 2 : 3.5;
        c2d.fillRect(
          seg.x * cell + pad,
          seg.y * cell + pad,
          cell - pad * 2,
          cell - pad * 2,
        );
      });

      hudScore.textContent = `${score} pts · Lv ${level}`;
      hudStatus.textContent = over
        ? "Game over — press R or Restart"
        : !started
        ? "Ready — press Start, Space or an arrow key"
        : paused
        ? "Paused"
        : "Running";
      if (playPauseBtn) {
        playPauseBtn.textContent = over
          ? "Play again"
          : paused
          ? started ? "Resume" : "Start"
          : "Pause";
      }
    }

    function tick() {
      if (paused || over) {
        stopTick();
        return;
      }
      dir = queuedDir;
      const res = stepSnake(snake, dir, food, SIZE);
      if (res.dead) {
        over = true;
        stopTick();
        paint();
        recordScore("snake", score, level, startedAt);
        return;
      }
      snake = res.snake;
      if (res.ate) {
        score += 10 * level;
        level = 1 + Math.floor(score / 60);
        spawnFood();
        scheduleTick();
      }
      paint();
    }

    function scheduleTick() {
      stopTick();
      if (paused || over || document.hidden) return;
      const ms = Math.max(75, 155 - (level - 1) * 10);
      timerId = setInterval(tick, ms);
    }

    function beginIfReady() {
      if (over) return;
      if (!started) {
        started = true;
        startedAt = Date.now();
      }
      if (paused) {
        paused = false;
        scheduleTick();
      }
    }

    function togglePause() {
      if (over) {
        reset(true);
        return;
      }
      if (!started && document.hidden) return;
      if (!started) {
        started = true;
        startedAt = Date.now();
        paused = false;
      } else if (paused && document.hidden) {
        return;
      } else {
        paused = !paused;
      }
      if (paused) stopTick();
      else scheduleTick();
      paint();
    }

    function setDir(nx, ny) {
      if (nx === -dir.x && ny === -dir.y) return;
      queuedDir = { x: nx, y: ny };
      beginIfReady();
      paint();
    }

    function reset(autoStart = true) {
      rand = newRng();
      snake = [
        { x: 8, y: 8 },
        { x: 7, y: 8 },
        { x: 6, y: 8 },
      ];
      dir = { x: 1, y: 0 };
      queuedDir = { x: 1, y: 0 };
      score = 0;
      level = 1;
      started = autoStart;
      paused = !autoStart;
      over = false;
      startedAt = Date.now();
      spawnFood();
      scheduleTick();
      paint();
    }

    function onVisibility() {
      if (document.hidden && !paused && !over) {
        paused = true;
        stopTick();
        paint();
      }
    }

    function onKey(e) {
      if (isShortcutBlocked(e)) return;
      if (e.key === "ArrowUp" || e.key === "w" || e.key === "W") {
        e.preventDefault();
        setDir(0, -1);
      } else if (e.key === "ArrowDown" || e.key === "s" || e.key === "S") {
        e.preventDefault();
        setDir(0, 1);
      } else if (e.key === "ArrowLeft" || e.key === "a" || e.key === "A") {
        e.preventDefault();
        setDir(-1, 0);
      } else if (e.key === "ArrowRight" || e.key === "d" || e.key === "D") {
        e.preventDefault();
        setDir(1, 0);
      } else if (e.key === " " || e.key === "p" || e.key === "P") {
        e.preventDefault();
        togglePause();
      } else if (e.key === "r" || e.key === "R") {
        e.preventDefault();
        reset(true);
      }
    }

    const dpad = el("div", "zar-dpad");
    playPauseBtn = el("button", "z-btn z-btn-primary", "Start");
    playPauseBtn.type = "button";
    playPauseBtn.addEventListener("click", togglePause);
    const restartBtn = el("button", "z-btn zs-quiet-btn", "Restart");
    restartBtn.type = "button";
    restartBtn.addEventListener("click", () => reset(true));
    dpad.append(playPauseBtn, restartBtn);

    const arrows = el("div", "zar-dpad-arrows");
    for (
      const [label, dx, dy] of [
        ["Up", 0, -1],
        ["Left", -1, 0],
        ["Down", 0, 1],
        ["Right", 1, 0],
      ]
    ) {
      const b = el("button", "z-btn zs-quiet-btn", label);
      b.type = "button";
      b.addEventListener("click", () => setDir(dx, dy));
      arrows.append(b);
    }

    canvas.addEventListener("click", () => {
      if (!started || paused) togglePause();
    });
    document.addEventListener("keydown", onKey);
    document.addEventListener("visibilitychange", onVisibility);
    spawnFood();
    paint();
    stage.replaceChildren(canvas, dpad, arrows);

    return () => {
      stopTick();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }

  function mountBreaker(stage, hudScore, hudStatus) {
    const canvas = el("canvas", "zar-canvas zar-canvas-wide");
    canvas.width = 480;
    canvas.height = 300;
    const c2d = canvas.getContext("2d");

    const paddleW = 92;
    const paddleY = 266;
    let paddleX = (canvas.width - paddleW) / 2;
    let ball = { x: canvas.width / 2, y: 238, vx: 3.3, vy: -3.5 };
    let bricks = [];
    let score = 0;
    let level = 1;
    let lives = 3;
    let started = false;
    let paused = true;
    let over = false;
    let startedAt = Date.now();
    let rafId = null;
    let playPauseBtn = null;

    function stopLoop() {
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
    }

    function ensureLoop() {
      if (rafId === null && !paused && !over && !document.hidden) {
        rafId = requestAnimationFrame(step);
      }
    }

    function buildBricks() {
      bricks = [];
      const cols = 8;
      const gap = 6;
      const side = 18;
      const w = (canvas.width - side * 2 - gap * (cols - 1)) / cols;
      for (let r = 0; r < 5; r++) {
        for (let c = 0; c < cols; c++) {
          bricks.push({
            x: side + c * (w + gap),
            y: 26 + r * 22,
            w,
            h: 16,
            row: r,
            alive: true,
          });
        }
      }
    }

    function paint() {
      const pal = readPalette();
      const rowColors = ["#e05a5a", "#e09145", "#3aa675", "#3b82d6", "#7c63d6"];
      c2d.fillStyle = pal.bg;
      c2d.fillRect(0, 0, canvas.width, canvas.height);

      for (const br of bricks) {
        if (!br.alive) continue;
        c2d.fillStyle = rowColors[br.row ?? 0] ?? pal.accent;
        c2d.beginPath();
        c2d.roundRect(br.x, br.y, br.w, br.h, 3);
        c2d.fill();
        c2d.fillStyle = "rgba(255, 255, 255, 0.22)";
        c2d.fillRect(br.x + 2, br.y + 1, br.w - 4, 3);
      }

      c2d.fillStyle = pal.ink;
      c2d.beginPath();
      c2d.roundRect(paddleX, paddleY, paddleW, 10, 5);
      c2d.fill();

      c2d.fillStyle = pal.accent;
      c2d.beginPath();
      c2d.arc(ball.x, ball.y, 6.5, 0, Math.PI * 2);
      c2d.fill();

      hudScore.textContent = `${score} pts · Lives ${lives}`;
      hudStatus.textContent = over
        ? "Out of orbs — press R to play again"
        : !started
        ? "Ready — click Start, click the board or press Space"
        : paused
        ? "Paused"
        : `Wave ${level}`;
      if (playPauseBtn) {
        playPauseBtn.textContent = over
          ? "Play again"
          : paused
          ? started ? "Resume" : "Start"
          : "Pause";
      }
    }

    function step() {
      rafId = null;
      if (paused || over || document.hidden) {
        paint();
        return;
      }
      ball.x += ball.vx;
      ball.y += ball.vy;
      if (ball.x < 7 || ball.x > canvas.width - 7) ball.vx *= -1;
      if (ball.y < 7) ball.vy *= -1;

      if (
        ball.vy > 0 &&
        ball.y >= paddleY - 4 &&
        ball.y <= paddleY + 10 &&
        ball.x >= paddleX &&
        ball.x <= paddleX + paddleW
      ) {
        const hit = (ball.x - (paddleX + paddleW / 2)) / (paddleW / 2);
        ball.vx = hit * 4.4;
        ball.vy = -Math.abs(ball.vy);
      }

      for (const br of bricks) {
        if (!br.alive) continue;
        if (
          ball.x >= br.x &&
          ball.x <= br.x + br.w &&
          ball.y >= br.y &&
          ball.y <= br.y + br.h
        ) {
          br.alive = false;
          ball.vy *= -1;
          score += 15 * level;
          break;
        }
      }

      if (bricks.every((b) => !b.alive)) {
        level += 1;
        ball.vx *= 1.08;
        ball.vy = -Math.abs(ball.vy * 1.08);
        ball.x = canvas.width / 2;
        ball.y = 228;
        buildBricks();
      }

      if (ball.y > canvas.height + 8) {
        lives -= 1;
        if (lives <= 0) {
          over = true;
          stopLoop();
          paint();
          recordScore("breaker", score, level, startedAt);
          return;
        }
        ball = { x: paddleX + paddleW / 2, y: 238, vx: 3.3, vy: -3.5 };
      }

      paint();
      ensureLoop();
    }

    function togglePause() {
      if (over) {
        reset(true);
        return;
      }
      if (!started && document.hidden) return;
      if (!started) {
        started = true;
        startedAt = Date.now();
        paused = false;
      } else if (paused && document.hidden) {
        return;
      } else {
        paused = !paused;
      }
      if (paused) stopLoop();
      else ensureLoop();
      paint();
    }

    function reset(autoStart = true) {
      stopLoop();
      score = 0;
      level = 1;
      lives = 3;
      over = false;
      started = autoStart;
      paused = !autoStart;
      startedAt = Date.now();
      ball = { x: canvas.width / 2, y: 238, vx: 3.3, vy: -3.5 };
      paddleX = (canvas.width - paddleW) / 2;
      buildBricks();
      paint();
      ensureLoop();
    }

    function onVisibility() {
      if (document.hidden && !paused && !over) {
        paused = true;
        stopLoop();
        paint();
      }
    }

    canvas.addEventListener("pointermove", (e) => {
      const rect = canvas.getBoundingClientRect();
      if (!rect.width) return;
      const rel = ((e.clientX - rect.left) / rect.width) * canvas.width;
      paddleX = Math.max(
        8,
        Math.min(canvas.width - paddleW - 8, rel - paddleW / 2),
      );
      if (paused || over) paint();
    });

    canvas.addEventListener("click", () => {
      if (!started || paused) togglePause();
    });

    function onKey(e) {
      if (isShortcutBlocked(e)) return;
      if (e.key === "ArrowLeft" || e.key === "a" || e.key === "A") {
        e.preventDefault();
        paddleX = Math.max(8, paddleX - 24);
        if (!started && !over) togglePause();
        else if (paused || over) paint();
      } else if (e.key === "ArrowRight" || e.key === "d" || e.key === "D") {
        e.preventDefault();
        paddleX = Math.min(canvas.width - paddleW - 8, paddleX + 24);
        if (!started && !over) togglePause();
        else if (paused || over) paint();
      } else if (e.key === " " || e.key === "p" || e.key === "P") {
        e.preventDefault();
        togglePause();
      } else if (e.key === "r" || e.key === "R") {
        e.preventDefault();
        reset(true);
      }
    }

    const bar = el("div", "zar-dpad");
    playPauseBtn = el("button", "z-btn z-btn-primary", "Start");
    playPauseBtn.type = "button";
    playPauseBtn.addEventListener("click", togglePause);
    const restartBtn = el("button", "z-btn zs-quiet-btn", "Restart");
    restartBtn.type = "button";
    restartBtn.addEventListener("click", () => reset(true));
    bar.append(playPauseBtn, restartBtn);

    buildBricks();
    document.addEventListener("keydown", onKey);
    document.addEventListener("visibilitychange", onVisibility);
    paint();
    stage.replaceChildren(canvas, bar);

    return () => {
      stopLoop();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }

  function mount2048(stage, hudScore, hudStatus, newRng) {
    let rand = newRng();
    let grid = [
      [0, 0, 0, 0],
      [0, 0, 0, 0],
      [0, 0, 0, 0],
      [0, 0, 0, 0],
    ];
    let score = 0;
    let moves = 0;
    let over = false;
    let startedAt = Date.now();

    const boardEl = el("div", "zar-board-2048");

    function spawnTile() {
      const empties = [];
      for (let r = 0; r < 4; r++) {
        for (let c = 0; c < 4; c++) {
          if (grid[r][c] === 0) empties.push([r, c]);
        }
      }
      if (!empties.length) return;
      const [r, c] = empties[Math.floor(rand() * empties.length)];
      grid[r][c] = rand() < 0.9 ? 2 : 4;
    }

    function hasMoves() {
      for (let r = 0; r < 4; r++) {
        for (let c = 0; c < 4; c++) {
          if (grid[r][c] === 0) return true;
          if (c < 3 && grid[r][c] === grid[r][c + 1]) return true;
          if (r < 3 && grid[r][c] === grid[r + 1][c]) return true;
        }
      }
      return false;
    }

    function move(direction) {
      if (over) return;
      let anyMoved = false;
      const next = grid.map((r) => [...r]);

      const readLine = (i) => {
        if (direction === "left") return next[i];
        if (direction === "right") return [...next[i]].reverse();
        if (direction === "up") {
          return [next[0][i], next[1][i], next[2][i], next[3][i]];
        }
        return [next[3][i], next[2][i], next[1][i], next[0][i]];
      };
      const writeLine = (i, line) => {
        if (direction === "left") next[i] = line;
        else if (direction === "right") next[i] = [...line].reverse();
        else if (direction === "up") {
          for (let r = 0; r < 4; r++) next[r][i] = line[r];
        } else {
          for (let r = 0; r < 4; r++) next[3 - r][i] = line[r];
        }
      };

      for (let i = 0; i < 4; i++) {
        const res = slide2048Row(readLine(i));
        if (res.moved) anyMoved = true;
        score += res.gained;
        writeLine(i, res.row);
      }

      if (!anyMoved) return;
      grid = next;
      moves += 1;
      spawnTile();
      if (!hasMoves()) {
        over = true;
        const maxTile = Math.max(...grid.flat());
        recordScore("tiles2048", score, maxTile, startedAt);
      }
      renderBoard();
    }

    function renderBoard() {
      boardEl.replaceChildren();
      let maxTile = 2;
      for (let r = 0; r < 4; r++) {
        for (let c = 0; c < 4; c++) {
          const val = grid[r][c];
          if (val > maxTile) maxTile = val;
          const cell = el(
            "div",
            `zar-tile${val >= 64 ? " is-high" : ""}`,
            val > 0 ? String(val) : "",
          );
          boardEl.append(cell);
        }
      }
      hudScore.textContent = `${score} pts · Best tile ${maxTile}`;
      hudStatus.textContent = over
        ? `No moves left after ${moves} slides`
        : `${moves} moves`;
    }

    function reset() {
      rand = newRng();
      grid = [
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [0, 0, 0, 0],
      ];
      score = 0;
      moves = 0;
      over = false;
      startedAt = Date.now();
      spawnTile();
      spawnTile();
      renderBoard();
    }

    function onKey(e) {
      if (isShortcutBlocked(e)) return;
      if (e.key === "ArrowLeft" || e.key === "a" || e.key === "A") {
        e.preventDefault();
        move("left");
      } else if (e.key === "ArrowRight" || e.key === "d" || e.key === "D") {
        e.preventDefault();
        move("right");
      } else if (e.key === "ArrowUp" || e.key === "w" || e.key === "W") {
        e.preventDefault();
        move("up");
      } else if (e.key === "ArrowDown" || e.key === "s" || e.key === "S") {
        e.preventDefault();
        move("down");
      } else if (e.key === "r" || e.key === "R") {
        e.preventDefault();
        reset();
      }
    }

    const controls = el("div", "zar-dpad");
    for (
      const [label, dir] of [
        ["Up", "up"],
        ["Left", "left"],
        ["Down", "down"],
        ["Right", "right"],
      ]
    ) {
      const b = el("button", "z-btn zs-quiet-btn", label);
      b.type = "button";
      b.addEventListener("click", () => move(dir));
      controls.append(b);
    }
    const saveRun = el("button", "z-btn zs-quiet-btn", "Bank score & restart");
    saveRun.type = "button";
    saveRun.addEventListener("click", () => {
      if (score > 0 && !over) {
        recordScore("tiles2048", score, Math.max(...grid.flat()), startedAt);
      }
      reset();
    });
    controls.append(saveRun);

    reset();
    document.addEventListener("keydown", onKey);
    stage.replaceChildren(boardEl, controls);
    return () => document.removeEventListener("keydown", onKey);
  }

  function mountMemory(stage, hudScore, hudStatus, newRng) {
    let rand = newRng();
    const padsWrap = el("div", "zar-pads");
    const padBtns = ["1 · North", "2 · East", "3 · South", "4 · West"].map(
      (label, idx) => {
        const b = el("button", "zar-pad", label);
        b.type = "button";
        b.addEventListener("click", () => pressPad(idx));
        padsWrap.append(b);
        return b;
      },
    );

    let seq = [];
    let cursor = 0;
    let showing = false;
    let score = 0;
    let over = false;
    let startedAt = Date.now();
    const timeouts = new Set();

    function later(fn, ms) {
      const id = setTimeout(() => {
        timeouts.delete(id);
        fn();
      }, ms);
      timeouts.add(id);
    }

    function flashPad(idx, ms = 320) {
      padBtns.forEach((b, i) => b.classList.toggle("is-lit", i === idx));
      later(() => padBtns[idx]?.classList.remove("is-lit"), ms);
    }

    function nextRound() {
      seq.push(Math.floor(rand() * 4));
      cursor = 0;
      showing = true;
      hudScore.textContent = `${score} pts · Round ${seq.length}`;
      hudStatus.textContent = "Watch sequence…";
      seq.forEach((padIdx, stepIdx) => {
        later(() => flashPad(padIdx, 280), 420 * (stepIdx + 1));
      });
      later(() => {
        showing = false;
        hudStatus.textContent = "Your turn (keys 1–4 or click)";
      }, 420 * (seq.length + 1));
    }

    function pressPad(idx) {
      if (showing || over) return;
      flashPad(idx, 180);
      if (seq[cursor] !== idx) {
        over = true;
        hudStatus.textContent = "Missed pad — press R or Restart";
        recordScore("memory", score, seq.length, startedAt);
        return;
      }
      cursor += 1;
      score += 25;
      hudScore.textContent = `${score} pts · Round ${seq.length}`;
      if (cursor >= seq.length) {
        showing = true;
        later(nextRound, 450);
      }
    }

    function reset() {
      rand = newRng();
      for (const id of timeouts) clearTimeout(id);
      timeouts.clear();
      seq = [];
      cursor = 0;
      score = 0;
      over = false;
      startedAt = Date.now();
      nextRound();
    }

    function onVisibility() {
      if (document.hidden && !over) {
        for (const id of timeouts) clearTimeout(id);
        timeouts.clear();
        showing = true;
        hudStatus.textContent = "Paused — press R or Restart";
      }
    }

    function onKey(e) {
      if (isShortcutBlocked(e)) return;
      if (["1", "2", "3", "4"].includes(e.key)) {
        e.preventDefault();
        pressPad(Number(e.key) - 1);
      } else if (e.key === "r" || e.key === "R") {
        e.preventDefault();
        reset();
      }
    }

    const bar = el("div", "zar-dpad");
    const restartBtn = el("button", "z-btn zs-quiet-btn", "Restart");
    restartBtn.type = "button";
    restartBtn.addEventListener("click", reset);
    bar.append(restartBtn);

    reset();
    document.addEventListener("keydown", onKey);
    document.addEventListener("visibilitychange", onVisibility);
    stage.replaceChildren(padsWrap, bar);

    return () => {
      for (const id of timeouts) clearTimeout(id);
      timeouts.clear();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }

  function renderCabinet() {
    const split = el("div", "za-split za-split-sidebar-left");

    const menu = el("div", "za-panel");
    menu.append(el("h3", "za-panel-title", "Cabinet games"));
    renderMenuInto(menuListSlot);
    menu.append(menuListSlot);

    const active =
      (state.data.games || []).find((g) => g.id === state.selectedGame) ||
      state.data.games?.[0];

    const stagePanel = el("div", "za-panel");
    if (active) {
      const newRng = () => makeRng(Boolean(active.isDaily));
      const head = el("div", "za-panel-head");
      const hudScore = badge(`${active.highScore} best`, "accent");
      const hudStatus = el("span", "z-meta", active.controls);
      const favBtn = el(
        "button",
        "z-btn zs-quiet-btn",
        active.favourite ? "Starred" : "Star",
      );
      favBtn.type = "button";
      favBtn.addEventListener(
        "click",
        () => post("favourite", { gameId: active.id }),
      );
      const right = el("div", "za-bar");
      right.append(hudScore, favBtn);
      head.append(el("h3", "za-panel-title", active.title), right);

      const stage = el("div", "zar-stage");
      const stageWrap = el("div", "zar-stage-grid");
      const sideHud = el("div", "zar-side-hud");
      sideHud.append(hudStatus, el("p", "z-help", active.controls));
      stageWrap.append(stage, sideHud);
      stagePanel.append(head, stageWrap);

      if (active.id === "breaker") {
        gameCleanup = mountBreaker(stage, hudScore, hudStatus);
      } else if (active.id === "tiles2048") {
        gameCleanup = mount2048(stage, hudScore, hudStatus, newRng);
      } else if (active.id === "memory") {
        gameCleanup = mountMemory(stage, hudScore, hudStatus, newRng);
      } else {
        gameCleanup = mountSnake(stage, hudScore, hudStatus, newRng);
      }
      const controlsBar = stage.querySelector(".zar-dpad");
      if (controlsBar) sideHud.insertBefore(controlsBar, sideHud.lastChild);
      const arrowsBar = stage.querySelector(".zar-dpad-arrows");
      if (arrowsBar) sideHud.insertBefore(arrowsBar, sideHud.lastChild);
    }

    split.append(menu, stagePanel);
    return split;
  }

  function renderScores() {
    const panel = el("div", "za-panel");
    const head = el("div", "za-panel-head");
    head.append(el("h3", "za-panel-title", "Personal records & recent runs"));
    const resetBtn = el("button", "z-btn zs-quiet-btn", "Reset all scores");
    resetBtn.type = "button";
    resetBtn.addEventListener("click", () => post("reset", {}));
    head.append(resetBtn);
    panel.append(head);

    const runs = state.data.runs || [];
    if (!runs.length) {
      panel.append(
        emptyState(
          "No runs saved yet",
          "Play a cabinet game to post your first high score.",
        ),
      );
    } else {
      const byId = new Map(
        (state.data.games || []).map((g) => [g.id, g.title]),
      );
      const list = el("div", "za-list");
      for (const r of runs) {
        const row = el("div", "za-row");
        const main = el("div", "za-row-main");
        main.append(
          el(
            "strong",
            "za-row-title",
            `${byId.get(r.gameId) || r.gameId} · ${r.score} pts`,
          ),
          el(
            "span",
            "z-meta",
            `Level ${r.level} · ${r.durationSec}s · ${
              formatRelativeTime(r.createdAt)
            }`,
          ),
        );
        row.append(
          main,
          r.isRecord ? badge("Record", "ok") : badge("Run", "neutral"),
        );
        list.append(row);
      }
      panel.append(list);
    }
    return panel;
  }

  function draw() {
    stopCurrentGame();
    const head = el("div", "za-head");
    const titles = el("div", "za-head-titles");
    titles.append(
      el("h2", "za-app-title", "Arcade"),
      el("p", "z-help", "Quick offline action and puzzle games"),
    );
    const actions = el("div", "za-bar");
    actions.append(
      viewTabs(
        VIEWS,
        state.view,
        (id) => {
          state.view = id;
          draw();
        },
        "Arcade views",
      ),
    );
    if (state.data.canUndo) {
      const undoBtn = el("button", "z-btn zs-quiet-btn", "Undo");
      undoBtn.type = "button";
      undoBtn.addEventListener("click", () => post("undo", {}));
      actions.append(undoBtn);
    }
    head.append(titles, actions);

    renderStatsInto(statsSlot);

    const body = state.view === "scores" ? renderScores() : renderCabinet();
    root.replaceChildren(head, statsSlot, body);
  }

  draw();
  return stopCurrentGame;
}
