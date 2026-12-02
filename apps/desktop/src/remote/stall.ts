/**
 * Item 1096: "Away is not answering" within ~3 s, not after ~35.
 *
 * On Dec 2, 2026 (item 1092) Fly's proxy held every request to Away ~35 s and then answered 503 "[PR01] no known
 * healthy instances"; the page sat on its old view with no word. Two cues now:
 *
 * - a read (GET) to a host whose headers have not come back in [`STALL_MS`] marks that host stalled — the page shows
 *   "not answering yet" while the call goes on (a cold wake answers in ~1.9 s, measured 1092; nothing is cut short);
 *   only reads, since a write can rightly take long (a voice rendering, a model's brief) before its headers;
 * - a gateway's answer (502–504, [`gatewayDown`]) is "the host is not answering": `Client.call` throws `Unreachable`
 *   for it, so the offline bar shows and a send is held, as for a dead address.
 *
 * Any answer from the host (or a failure, which the offline bar takes over) clears its stall.
 */

export const STALL_MS = 3000;

/** The one 503 the host itself sends (Home's stage asked of Away; `home_phone_routes.rs`) — a real answer. */
const OWN_503 = "Home's stage answers only from the Mac";

/** Whether a response is a gateway saying the host behind it did not answer. */
export function gatewayDown(status: number, body: string): boolean {
  if (status < 502 || status > 504) return false;
  return !(status === 503 && body.startsWith(OWN_503));
}

type Listener = (stalled: ReadonlySet<string>) => void;

export class StallWatch {
  private next = 1;
  private pending = new Map<number, { base: string; timer: ReturnType<typeof setTimeout> | null }>();
  private stalledBases = new Set<string>();
  private listeners = new Set<Listener>();

  constructor(private ms = STALL_MS) {}

  /** A call to `base` starts; the id to hand to `end`. */
  begin(base: string, method = "GET"): number {
    const id = this.next++;
    const read = method.toUpperCase() === "GET";
    const timer = read
      ? setTimeout(() => {
          if (!this.pending.has(id) || this.stalledBases.has(base)) return;
          this.stalledBases.add(base);
          this.emit();
        }, this.ms)
      : null;
    this.pending.set(id, { base, timer });
    return id;
  }

  /** The call `id` ended — answered, or failed (the offline bar's to say). */
  end(id: number): void {
    const p = this.pending.get(id);
    if (!p) return;
    if (p.timer) clearTimeout(p.timer);
    this.pending.delete(id);
    if (this.stalledBases.delete(p.base)) this.emit();
  }

  stalled(base: string): boolean {
    return this.stalledBases.has(base);
  }

  subscribe(fn: Listener): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  private emit(): void {
    const now = new Set(this.stalledBases);
    for (const fn of this.listeners) fn(now);
  }
}

/** The page's one watch, fed by `Client.call`. */
export const stalls = new StallWatch();

/** The bar's line for a stalled host. */
export function stallLine(hostWord: string): string {
  return `${hostWord} is not answering yet — still trying. If this stays, its server may be down; messages you send are held.`;
}
