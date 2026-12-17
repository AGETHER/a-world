# A-WORLD browser quickstart

The browser entry point displays the current realm server health and version. The
browser requests the same-origin `/health` endpoint. This is a liveness check
for the HTTP service.

## Development

Install Node.js 22 or later, the pnpm version specified in the root
`package.json`, the pinned Rust toolchain, and Docker Compose. From the root:

```sh
pnpm install --frozen-lockfile
docker compose up -d --wait postgres
DATABASE_URL=postgres://aworld:aworld_dev@127.0.0.1:5432/aworld cargo run --locked -p aworld-server
```

Use the example database URL only with the local development database. In
PowerShell, set `$env:DATABASE_URL` before running Cargo.

In another terminal, run `pnpm -C apps/web dev` and open
<http://127.0.0.1:5173>. The development proxy forwards `/health` to
`http://127.0.0.1:8080` by default. Set `AWORLD_WEB_BACKEND` to another
HTTP(S) origin before starting Vite when using another realm server address.

## Build and verify

```sh
pnpm -C apps/web typecheck
pnpm -C apps/web build
curl --fail http://127.0.0.1:8080/health
pnpm -C apps/web exec playwright install chromium
pnpm -C apps/web preview
```

Keep the preview running and execute `pnpm -C apps/web test:smoke` in a
separate terminal. It opens the built app at <http://127.0.0.1:4173>, checks
the version in the real health response, and repeats the health check using the
on-page button. Set `AWORLD_WEB_URL` to test another deployment.
`AWORLD_BROWSER_CHANNEL` can select an installed Playwright-supported browser,
for example `msedge`.

## Deploy

The checked-in Nginx example runs the web frontend on the same machine as a
running realm server. Build with `pnpm -C apps/web build`, then on a Debian
or Ubuntu host with Nginx installed run:

```sh
sudo install -d /srv/aworld-web
sudo cp -a apps/web/dist/. /srv/aworld-web/
sudo install -m 0644 apps/web/nginx.conf /etc/nginx/conf.d/aworld-web.conf
sudo nginx -t
sudo systemctl reload nginx
curl --fail http://127.0.0.1:8090/health
```

The site is available at <http://127.0.0.1:8090> on the host. To publish it,
configure the public TLS entry point to forward to that address. When the realm
server listens elsewhere, update the `proxy_pass` destination in the deployed
Nginx configuration. The web build needs no environment secrets.
