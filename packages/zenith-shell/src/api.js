// The shell's only way to zenithd: a session token for changes, JSON both ways, and plain
// errors. zenithd answers only its own pages (Host and Origin checks), so this file has
// no secrets of its own.

export class Core {
  constructor(base = "", fetchFn = globalThis.fetch?.bind(globalThis)) {
    this.base = base;
    this.fetch = fetchFn;
    this.token = null;
  }

  /** Fetch this start's token; changes need it. */
  async start() {
    const s = await this.get("/api/session");
    this.token = s.token;
    return this;
  }

  get(path) {
    return this.#call("GET", path);
  }

  post(path, body = {}) {
    return this.#call("POST", path, body);
  }

  async #call(method, path, body) {
    const init = { method, cache: "no-store", headers: {} };
    if (body !== undefined) {
      init.headers["Content-Type"] = "application/json";
      init.headers["X-Zenith-Token"] = this.token ?? "";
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
    if (!res.ok) {
      throw new Error(data?.error ?? `Zenith's core said ${res.status}`);
    }
    return data;
  }
}
