/**
 * Item 1063b: the pure half of Settings' "Keep chats warm from the away server while this Mac is closed" —
 * the label and the two-line sub-line from the backend's `fly_warm_status`. No state and no Tauri here.
 * The switch is a Mac setting: asides and the phone show nothing of it.
 */
import type { FlyWarmStatus } from "./api";

export const FLY_WARM_LABEL = "Keep chats warm from the away server while this Mac is closed";

/** The first line: what it needs. */
export const FLY_WARM_NEEDS = "Off until the away server is deployed for it";

/** The second line: the server's state in plain words (null while unread). */
export function flyWarmState(s: FlyWarmStatus | null): string {
  if (!s) return "Reading…";
  if (!s.on) return s.owed > 0 ? "Off · letting the server's chats go" : "Off · nothing is sent";
  switch (s.server) {
    case "no-server":
      return "No away server is set up";
    case "old":
      return "The away server is not deployed for it yet";
    case "unreachable":
      return "The away server is not answering · this Mac does not ping the chats it holds";
    case "checking":
      return "Asking the away server…";
    default:
      break;
  }
  if (s.stopped) return "Stopped after a ping missed · switch off and on to restart";
  if (s.server_cli && s.mac_cli && s.server_cli !== s.mac_cli)
    return `Claude Code differs (Mac ${s.mac_cli}, server ${s.server_cli}) · the server will not ping`;
  const n = s.held.length;
  const pinged =
    n === 0 ? "On · the server holds no chats now" : `On · the server holds ${n} chat${n === 1 ? "" : "s"}`;
  // Blocker 2437: a kit it will not ping is never counted as held.
  const m = (s.not_pinged ?? []).length;
  if (m === 0) return pinged;
  const why = s.not_pinged_why ?? "";
  const short = why.length > 80 ? `${why.slice(0, 79).trimEnd()}…` : why;
  const not = `${m} chat${m === 1 ? "" : "s"} not pinged${short ? `: ${short}` : ""}`;
  return n === 0 ? `On · ${not}` : `${pinged} · ${not}`;
}

/** Both lines, for the sub-line under the label. */
export function flyWarmSubline(s: FlyWarmStatus | null): string {
  return `${FLY_WARM_NEEDS}\n${flyWarmState(s)}`;
}
