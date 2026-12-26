# WP-07 — Product fix: proxy Fake Rails `/ready` in the generated Nginx vhost

**Goal:** `https://127.0.0.1:8447/ready` returns the daemon's readiness JSON, not the SPA HTML, so
the Fake Rails dashboard shows Ready and the UAT does not have to apologise for `/ready`.

**Requirements / coverage:** R7; C-41, C-12; owner Gate A mandatory correction “Fake Rails `/ready`
returns portal HTML through Nginx until the Nginx proxy fix”.
**Depends on:** nothing for source; deploy the generated Nginx vhost with a Fake Rails tier or
full local update (`./deploy/deploy.sh deploy/deploy.local.env --update --only=fake-rails --yes --verbose`).

**Read first:** `backend-rs/crates/pg-deploy-plan/src/nginx.rs:2098-2215`
(`render_fake_rails_vhost`); `backend-rs/bins/fake-rails-rs/src/http.rs:277-300`; existing nginx
vhost tests in `nginx.rs`; `backend-rs/crates/pg-deploy-plan/README.md` (hand-written; generated
`backend-rs/bins/*/blueprint.md` is updated only by WP-15).

**Change:**
1. In `render_fake_rails_vhost` right after the existing `location /health` block add:
   ```
       location = /ready {
           proxy_pass http://<input.upstream_name>/ready;
           proxy_set_header Host $host;
       }
   ```
   Use `writeln!` with `input.upstream_name` exactly like `/health`; keep `/control` unproxied
   (the control API stays on the internal TLS port; only `/ready` and `/health` are proxied).
2. Add a unit test in `nginx.rs` `fake_rails_vhost_proxies_ready_and_health` asserting the
   rendered config contains `location = /ready {`, `proxy_pass http://<upstream>/ready;` and
   still contains `location /health`. Update any existing snapshot/string test that counts
   locations.
3. Update the hand-written `backend-rs/crates/pg-deploy-plan/README.md` one-line note that the
   Fake Rails vhost proxies `/ready` and `/health`; do not touch generated `blueprint.md`
   (WP-15 regenerates it) and do not edit live `/etc/nginx` by hand; the deploy regenerates it.
**Must NOT touch:** Fake Rails daemon routes, auth, portal SPA, `try_files` fallback, UAT nginx,
any other vhost, product data, `build/**`.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith/backend-rs
cargo fmt --all --check
cargo clippy -p pg-deploy-plan --all-targets -- -D warnings
cargo test -p pg-deploy-plan --lib nginx::tests::fake_rails_vhost_proxies_ready_and_health
cd /home/salem/payment-gateway-monolith
./deploy/deploy.sh deploy/deploy.local.env --update --only=fake-rails --yes --verbose
# live:
curl -sk https://127.0.0.1:8447/ready -H 'Host: fakerails.internal'
# expect JSON with "ready":true and "storeMode":"postgres" (not "<!doctype html>")
# Full gate-05 passes after WP-08 deploys WP-05..WP-08; here verify named test + live /ready JSON.
```
**Browser steps:** Fake Rails portal dashboard at `https://127.0.0.1:8447/dashboard` shows
readiness check Ready (or all 6 checks pass) and no `Readiness endpoint unavailable`; direct
`/ready` shows JSON.
**Evidence:** test output, curl JSON (no secrets), dashboard screenshot/DOM note.
**Stop and ask:** if the portal uses a different readiness path or requires `/control/health`
proxied; record in `questions.md` and stop — do not proxy `/control/*`.
