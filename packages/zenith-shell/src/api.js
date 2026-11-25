// The shell's only way to zenithd: a session token for changes, JSON both ways, and plain
// errors. zenithd answers only its own pages (Host and Origin checks), so this file has
// no secrets of its own.

export class Core {
  constructor(base = "", fetchFn = globalThis.fetch?.bind(globalThis)) {
    this.base = base;
    this.fetch = fetchFn;
    this.token = null;
    // True when this page runs on another device, through the reach port (ADR-010).
    this.remote = false;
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
  async #call(method, path, body, again = true) {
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
      if (fresh) return this.#call(method, path, body, false);
    }
    if (!res.ok) {
      throw new Error(data?.error ?? `Zenith's core said ${res.status}`);
    }
    return data;
  }
}
