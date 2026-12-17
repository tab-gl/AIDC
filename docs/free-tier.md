# Free-tier provider comparison (verified December 2026)

All limits below were checked against the providers' current pricing pages and
independent comparisons in December 2026. They change frequently — re-verify
before relying on them.

## Rust container hosting (backend)

| Provider | Free compute | Persistence | Limits / gotchas | Verdict |
| --- | --- | --- | --- | --- |
| **Render** | 1 web service, 0.1 vCPU / 512 MB, 750 instance-hours per workspace per month | No free persistent disk; external DB | Spins down after 15 min idle with ~50 s cold start; 5 GB egress per month then $0.15/GB (account suspended if no card on file); 500 build minutes/month; custom domains + managed TLS free | **Chosen** — first-class Docker deploys, free TLS, sufficient for console traffic (Interactive Tiers — render.com) |
| Railway | Trial credits only | Volumes paid | $5 trial credit, no enduring free plan | Not viable |
| Koyeb | Free tier withdrawn for new users (Feb 2026) | — | Community reports confirm removal | Not viable |
| Fly.io | No always-free tier | Volumes paid | Pay-as-you-go only | Not viable |
| Vercel | Serverless functions (Node/Python only) | — | No Rust runtime; 10 s function timeout; 85 s middleware cap | Used for frontend + proxy only |
| Deno Deploy / Cloudflare Workers | Free compute | KV/D1 | No plain-TCP Postgres from Workers/Deno; no Rust container model | Not a fit for SQLx over TCP |
| AWS/GCP/Azure | 12-month trials | — | Expire; overkill | Not viable |
| Hetzner/Akamai/Vultr/OVH | Paid | — | — | Not viable |

## PostgreSQL (application data)

| Provider | Free | Limits / gotchas | Verdict |
| --- | --- | --- | --- |
| **Supabase (existing project)** | 2 active projects, 500 MB DB per project, 5 GB egress, 60 direct / 200 pooled connections, 7-day inactivity pause, 1-day logs | Project already hosts the Ace ID identity schema alongside the AIDC schema; no branch/database cloning on free tier (deploy requires short maintenance or shadow DB) | **Chosen** — zero migration risk; existing connection strings and RLS posture preserved |
| Neon | 0.5 GB, 191.9 compute-hours, autosuspend ~5 min, 5 projects | Attractive; a separate free project would isolate data from Ace ID | Future migration target if limits bind |
| Render Postgres | Free tier deprecated (30-day trial only) | — | Not viable |
| Supabase/Neon/GCP others | trial-only or duplicative | — | — |

## Frontend + edge

| Provider | Free | Notes | Verdict |
| --- | --- | --- | --- |
| **Vercel (existing)** | 100 GB egress, 60 s functions (Pro; Hobby 10 s) | Already serves `console.ace-base.cc`; same-origin `/api` + `/auth` proxy in `lib/vercel-proxy.js` needs `API_PROXY_TARGET` | **Kept** |
| Cloudflare Pages | Unlimited static + 100 k workers/day | No Rust; fine as CDN or alternative host | Optional CDN |
| Cloudflare DNS | Free | Host `console.ace-base.cc`; proxied records | **Used** for DNS (per deployment plan) |

## GitHub Actions

Free for public repositories (unlimited minutes) — `backend.yml` (fmt, clippy,
cargo test vs a real PostgreSQL service container, cargo audit) and the
existing `validate.yml` (typecheck, unit, build, Playwright e2e) run on every PR.

## Estimated operating limits (chosen stack)

| Resource | Budget | Console demand (est.) |
| --- | --- | --- |
| Backend compute | 0.1 vCPU / 512 MB, 750 instance-hours/month | Console is low-traffic; if always-on consumes ~720 h/month, fits under 750; sleep/wake keeps headroom |
| Backend egress | 5 GB/month | API JSON + uptime probes; probes ≤ 64 KiB each; expect < 1 GB |
| Cold start | ~50 s after 15 min idle | Acceptable for a console; uptime probe keeps it warm during active use |
| Build minutes | 500/month | ~1-3 min per backend image build with layer caching |
| DB size | 500 MB | Activity/credential rows are tiny; tens of thousands of rows per MB |
| DB connections | 60 direct / 200 pooled | SQLx pool capped at 10 (configurable) via the pooler |
| DB inactivity | Pauses after 7 days no queries | The console's uptime probes and usage wake it; see `docs/runbook.md` |
| Frontend egress | 100 GB | Static assets; trivial |
| CI minutes | Unlimited (public repo) | ~3-5 min per backend run, ~2 min frontend |
