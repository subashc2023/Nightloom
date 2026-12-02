# Nightloom's away server on Fly.io

The phone page and Claude Code turns while the Mac sleeps (nightshift item 268 step 2). One
machine, `nightloom-away-swaraag`, region `lax`, shared-cpu-2x / 2 GB (was 1x / 1 GB until voice; blocker
1187 holds that deploy), stopped when idle and
started by the next request; a 1 GB volume `nightloom_data` at `/data` holds the Nightloom home
(`/data/nightloom`), the CLI's HOME and session files (`/data/user`) and the work folder
(`/data/work`).

## Deploy (from the repo root)

    fly deploy . --config deploy/fly.toml --remote-only --ha=false

The build runs on Fly's builder (no Docker on the Mac). Secrets, never in files:
`CLAUDE_CODE_OAUTH_TOKEN` (from `claude setup-token`) and `NIGHTLOOM_REMOTE_TOKEN` (the phone's
bearer; the Mac keeps a copy in `~/.nightloom/remote/away-token`, mode 0600). The model is
`NIGHTLOOM_SERVE_MODEL` in `fly.toml`.

## Check

    scripts/remote-api-check.sh https://nightloom-away-swaraag.fly.dev "$(cat ~/.nightloom/remote/away-token)"

`serve` binds `0.0.0.0` only because the image sets `NIGHTLOOM_SERVE_PUBLIC=1`
(`Server::start_public`: plain HTTP behind Fly's TLS, a token of 32+ characters, every `/api`
route behind it).

Voice (item 246 part 4C): the image's `voice` stage runs `bin/voice-setup.sh` into
`/opt/nightloom/voice` (whisper.cpp's server built with `-DGGML_NATIVE=OFF`, `base.en` + `small.en`,
Piper in a venv, `en_US-lessac-medium`; ~0.9 GB); the entrypoint links `/data/nightloom/voice` to it
unless a real folder is there. `/api/state` then reports `voice`, and `/api/voice` works.

## Keep Mac chats warm (item 1063)

The away server can send a kept-warm chat's 55-minute ping while the Mac is closed. It only works
when the server's request is byte-equal to the Mac's (research 1053, T1 and T2'), so the image must
carry **the Mac's exact Claude Code version**. Deploy with it, from the repo root:

    fly deploy . --config deploy/fly.toml --remote-only --ha=false --depot=false --build-arg CC_VERSION="$(claude --version | awk '{print $1}')"

(`claude --version` prints `2.1.334 (Claude Code)`; `awk` keeps the number. `--build-arg NAME=VALUE`
per docs.fly.io's `fly deploy` reference.) The build installs Anthropic's native installer pinned to
that version and fails if the installed CLI says otherwise. Optional build args: `MAC_HOME`
(default `/Users/swaraagsistla`), `MAC_USER` (`swaraagsistla`), `MAC_TZ` (`America/Los_Angeles`).

**Without `CC_VERSION`** — every release roll's deploy (`bin/release-roll.sh`) — the image is what
it was before 1063 (the apt CLI), and the half stays off by itself: the server refuses every kit
whose CLI version differs from its own, and the Mac's status says the versions differ. So after a
roll, run the command above once more to turn it back on.

**When the Mac's CLI updates**, redeploy with the command above. Until then the server refuses to
ping (by design: another version's request would not match and would rewrite the whole cache).

**What the image adds with `CC_VERSION`:** the Mac's home as a real folder owned by `nightloom`
(the ping runs with `HOME` set to it and in the chat's own folder path, which the request holds),
`tzdata`, and `/etc/nightloom/fly-warm.env`, from which the entrypoint sets
`NIGHTLOOM_FLY_WARM_HOME` and `TZ` (the server refuses a kit from a Mac on another clock). The
root filesystem is reset at every machine start; that is fine — the server keeps each kit's
files on the volume and stages them at the Mac's paths before each ping.

**How it logs in:** a ping inherits `nightloom serve`'s environment, so it uses the
`CLAUDE_CODE_OAUTH_TOKEN` Fly secret, which does not depend on `HOME`. No credentials file is
staged or needed under the Mac's home.

**Switching it off:** on the Mac, its switch (`fly-warm.json` in Nightloom's config folder, off by default); on the
server, `NIGHTLOOM_FLY_WARM = "0"` in `fly.toml`'s `[env]` and a deploy (any value but `"1"` is off).

**Room:** the kits (session copies, config files, MCP recordings) may take
`NIGHTLOOM_FLY_WARM_MAX_MB` (400 MB by default) of the 1 GB volume, which also holds the Nightloom
home, the CLI's own home and the work folder. To give them more, grow the volume
(`fly volumes extend <volume id> --size 2`, size in GB; `fly volumes list` names the id) and raise
`NIGHTLOOM_FLY_WARM_MAX_MB` in `fly.toml`.

**What Fly bills while kits are live:** the machine stays up while any kit still has a ping to come
(it cannot know when the Mac closes), so it runs — and is billed as a running machine of the
`[[vm]]` size — through the hours the Mac would otherwise have kept those chats warm, instead of
stopping after 10 idle minutes. Fly's pricing page has the per-second rate; it is not quoted here.
