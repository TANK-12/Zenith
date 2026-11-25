// The shell's only way to zenithd: a session token for changes, JSON both ways, and plain
// errors. zenithd answers only its own pages (Host and Origin checks), so this file has
// no secrets of its own. An error carries zenithd's status and answer (err.status,
// err.data); a 423 anywhere but the sign-in itself means Zenith was locked meanwhile, and
// the page hears of it as zenith:locked. A 428 (behaviour sign-in's careful action while
// trust is low) asks onCareful for the passcode and, once it is right, tries again.

export class Core {
  constructor(base = "", fetchFn = globalThis.fetch?.bind(globalThis)) {
    this.base = base;
    this.fetch = fetchFn;
    this.token = null;
    // True when this page runs on another device, through the reach port (ADR-010).
    this.remote = false;
    // Asks for the passcode when a change is careful (behaviour.js): resolves true once
    // zenithd took it. Null: a 428 is an error like any other.
    this.onCareful = null;
  }

  /** Fetch this start's token (changes need it) and whether this is another device. */
  async start() {
    const s = await this.get("/api/session");
    this.token = s.token;
    this.remote = Boolean(s.remote);
    return this;
  }

  get(path) {
    return this.#call("GET", path);
  }

  post(path, body = {}) {
    return this.#call("POST", path, body);
  }

  /**
   * One request. A change refused with 403 is tried once more with a new token: zenithd
   * makes a new one each time it starts, so a restart (zenith-host starts it again when it
   * stops) leaves the page holding the old one. The token sent is kept, so a new one that
   * arrived while this request was on its way (zenith:core-restarted) still counts as new.
   */
  async #call(method, path, body, again = true, ask = true) {
    const init = { method, cache: "no-store", headers: {} };
    const sent = this.token ?? "";
    if (body !== undefined) {
      init.headers["Content-Type"] = "application/json";
      init.headers["X-Zenith-Token"] = sent;
      init.body = JSON.stringify(body);
    }
    let res;
    try {
      res = await this.fetch(this.base + path, init);
    } catch {
      throw new Error("Zenith's core did not answer");
    }
    let data = null;
    try {
      data = await res.json();
    } catch {
      data = null;
    }
    if (res.status === 403 && body !== undefined && again) {
      try {
        await this.start();
      } catch {
        // No new token: the refusal below stands.
      }
      const fresh = Boolean(this.token) && this.token !== sent;
      if (fresh) return this.#call(method, path, body, false, ask);
    }
    if (
      res.status === 428 && data?.code === "passcode" && ask && this.onCareful
    ) {
      let confirmed = false;
      try {
        confirmed = await this.onCareful(data, path, body);
      } catch {
        confirmed = false;
      }
      if (confirmed) return this.#call(method, path, body, again, false);
    }
    if (!res.ok) {
      const err = new Error(data?.error ?? `Zenith's core said ${res.status}`);
      err.status = res.status;
      err.data = data;
      // Refused because Zenith is locked: the lock screen says so, so callers need not.
      err.locked = res.status === 423 && !path.startsWith("/api/signin");
      if (err.locked) {
        globalThis.dispatchEvent?.(
          new CustomEvent("zenith:locked", { detail: data }),
        );
      }
      throw err;
    }
    return data;
  }
}
