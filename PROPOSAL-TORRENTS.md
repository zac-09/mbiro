# Proposal: torrent and magnet downloads

Status: draft for Isaac to approve. Nothing is built. Approving this means changing hard rule 12 in `AGENTS.md` and the scope list in `PLAN.md`.

## 1. What the user gets

- Paste a magnet link, or an http(s) link to a `.torrent` file, into Add download. It starts downloading into the same queue as everything else.
- Copy a magnet link and the app offers to download it, the same way it does for file and video links today.
- Click a magnet link in any browser and macOS hands it to the app.
- Open or drop a `.torrent` file on the app.
- Pause, resume, remove, the speed limit and per-category folders all work as they do for files.

## 2. What the user does not get

Speeds like a cloud service. Those services download on datacentre lines and hand over an HTTPS file. A local client is limited by the swarm and the user's line. Well-seeded torrents will fill the line; poorly seeded ones will be slow whatever we do.

aria2 is also a middling torrent client. It has no automatic port mapping (UPnP or NAT-PMP) and no uTP, so behind a home router it mostly makes outgoing connections only. On a healthy swarm this hardly matters. On a thin one, a dedicated torrent client will do better. Section 5 lists what we can tune.

## 3. Decisions needed from Isaac

| #   | Question                                     | Recommendation                                                                                                                                                                         |
| --- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Seeding after a download finishes            | Stop when the download finishes by default. A setting lets the user seed to a 1.0 ratio. Uploading during the download stays on, because peers send less to clients that send nothing. |
| 2   | Choosing files inside a torrent              | Not in the first cut: download everything. A file checklist is the first follow-up.                                                                                                    |
| 3   | After the trial ends                         | Torrents are switched off, like the video grabber.                                                                                                                                     |
| 4   | A `.torrent` caught by the browser extension | Saved as an ordinary file, not started. The extension gets no torrent or magnet code, to keep store review simple.                                                                     |
| 5   | Where this sits in the milestones            | A new milestone after M5, so it cannot delay store approval or launch. Say if you want it sooner.                                                                                      |
| 6   | Payment provider and legal review            | Ask both before any torrent code ships. Section 10 already has these items; torrents make them harder.                                                                                 |

## 4. How it works

### Build

`scripts/build-aria2.sh` passes `--disable-bittorrent` today. Removing that flag should be the whole change: with AppleTLS and no extra crypto libraries, aria2 1.37.0's `configure.ac` keeps BitTorrent on and uses Apple's hashing plus its own built-in bignum and ARC4 code. The binary would still link only system libraries, and the script's existing check enforces that. Metalink stays off.

This comes from reading `configure.ac`, not from building it. Proving it is the first step of the spike in section 8.

### Engine

Torrents run in the same `aria2c` process, behind the same `Engine` trait. No new helper, no new process, nothing linked into our binaries.

- **Magnet link:** `aria2.addUri` with the magnet as the only URI. aria2 first fetches the torrent's metadata as one download, then creates a second download for the files and links the two with `followedBy`. The engine follows that link so the job manager keeps seeing one job.
- **`.torrent` file from disk:** `aria2.addTorrent` with the file's contents.
- **http(s) link to a `.torrent`:** aria2 downloads it and follows it by itself (`--follow-torrent=mem`). This is only switched on for links added in the app. Browser-captured downloads get `follow-torrent=false` (decision 4).

Changes to our types:

- `Kind` gains `Torrent`. `AddRequest` gains the torrent file's bytes as an optional field, as `video` is today.
- `JobStatus` gains upload speed and seeder count. The name comes from the torrent's own name once metadata arrives; until then the row says it is finding the torrent.
- A job is `Done` when the files are complete (`onBtDownloadComplete`), not when seeding ends. Seeding shows as a small note on the finished row with a stop control.
- The add commands, the clipboard watcher and `URL_SCHEME_UNSUPPORTED` accept `magnet:` beside http and https. The extension socket keeps refusing it; the existing test for that stays.

### Surviving quit and relaunch

aria2 forgets its downloads when it restarts, and the job manager adds them again. For a torrent that means fetching the metadata again and then picking up from the `.aria2` control file beside the partial data. aria2 can cache metadata (`--bt-save-metadata`), but it writes the cache into the user's download folder, which we do not want. Whether re-adding resumes cleanly without it is a spike question.

### Network behaviour

This is new for the app and the user should be told plainly.

- aria2 opens a TCP port for peers and a UDP port for DHT on all interfaces. Rule 9 covers the RPC port only, and that stays on 127.0.0.1. Both new ports are picked at random per launch.
- DHT needs a bootstrap node and a routing table. The table is kept in Application Support. Without DHT, magnet links with no tracker cannot work.
- The user's IP address is visible to every peer in the swarm. The app uploads pieces to peers while it downloads.
- macOS may ask whether `aria2c` may accept incoming connections if the firewall is on. Local peer discovery stays off, which avoids the local-network permission prompt.

## 5. Speed settings

Set at launch, all aria2 options checked against the 1.37.0 manual:

| Option                        | aria2 default | Proposed             | Why                                                    |
| ----------------------------- | ------------- | -------------------- | ------------------------------------------------------ |
| `bt-max-peers`                | 55            | 120                  | More sources per torrent                               |
| `bt-request-peer-speed-limit` | 50K           | 5M                   | Keep looking for more peers until the download is fast |
| `enable-dht`, `enable-dht6`   | on, unset     | on, on               | Peers without trackers, on IPv4 and IPv6               |
| `enable-peer-exchange`        | on            | on                   | Peers share their peer lists                           |
| `seed-time`                   | unset         | 0                    | Decision 1; changes if the user turns seeding on       |
| `max-overall-upload-limit`    | none          | none, with a setting | Capping upload too hard slows the download             |
| `bt-detach-seed-only`         | off           | on                   | Seeding does not take queue slots                      |
| `bt-enable-lpd`               | off           | off                  | Avoids a permission prompt for little gain             |

The proposed numbers are starting points to measure in the spike, not known-good values.

No built-in tracker lists. They would mean shipping and updating a list of third-party hosts, which is close to what rule 3 forbids for video.

## 6. UI

Undesigned, so plain and built from `DESIGN.md` tokens.

- **Add download:** the URL field accepts magnet links. No quality picker and no connection count for a torrent, since neither applies.
- **Row:** same row. The segment bar shows overall progress; the detail line shows peers in place of connections.
- **Settings:** one new group: seed after finishing (off by default), upload limit.
- **Strings:** in the existing strings files. Help gets one new page and a new paragraph in the privacy page about IP visibility and uploading.

## 7. Rule and plan changes

`AGENTS.md`:

- **Rule 12** becomes: "BitTorrent and magnet support is aria2 only, in the app only. The extension has no torrent or magnet code. No torrent search, no tracker lists, no torrent site named anywhere."
- **Rule 3** is widened to cover torrent sites, trackers and indexers as well as video sites.
- **Rule 11** adds peer and DHT traffic for torrents the user started to the list of allowed network use.
- **Rule 9** adds: the peer and DHT ports are the only ports open beyond localhost.

`PLAN.md`: move torrents from "not in v1" to scope; add the engine notes to section 4; add the milestone to section 12; add the risks below to section 15; add "payment provider confirms torrents are acceptable" to section 10.

## 8. Spike, milestone and tests

**Spike (stop and report if it fails):** rebuild `aria2c` with BitTorrent on, confirm it still links only system libraries, and download one torrent from a magnet link through the existing engine. Then quit mid-download, relaunch, and confirm it resumes.

**Milestone done when:** a magnet link and a `.torrent` file each download a multi-file torrent of 2 GB or more that survives pause, quit, relaunch and a dropped network, and finishes with every piece verified, on a notarised build.

**Tests:** never against real swarms. The local test server gains a tiny HTTP tracker, and the tests start a second `aria2c` as the seeder for a torrent they generate. DHT is off in tests so nothing leaves the machine. Whether aria2 will connect to a peer on 127.0.0.1 is unchecked.

## 9. Not included

Torrent search, RSS, creating torrents, per-file priorities, streaming while downloading, port mapping, binding to a VPN interface, a proxy for peer traffic, private-tracker features.

## 10. Risks

| Risk                                                               | Mitigation                                                                    |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------- |
| Payment provider or legal review objects                           | Ask before building beyond the spike (decision 6)                             |
| Users expect cloud-service speeds                                  | Never promise them in copy; section 2 is the honest position                  |
| Users do not realise their IP is visible and they upload           | Say so on first torrent and in the privacy page                               |
| aria2 is weak on thin swarms                                       | Tuning in section 5; the engine trait allows a different torrent engine later |
| Browser store reviewers object to torrents                         | The extension is untouched                                                    |
| Notarisation or Gatekeeper treats the listening helper differently | Covered by the spike on a notarised build                                     |

## 11. What was and was not checked

- Checked against the aria2 1.37.0 manual: every option in section 5, the `addUri` and `addTorrent` calls, the status fields and the two completion notifications.
- Read but not built: `configure.ac`, for the claim that BitTorrent needs no extra libraries on macOS.
- Not checked: aria2's default DHT bootstrap node, resume after re-adding a magnet, loopback peers in tests, the firewall prompt on a signed build, and how fast the proposed settings are in practice.
