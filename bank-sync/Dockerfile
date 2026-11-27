# bank-sync: drives bank websites with Chromium. Node 24 runs the TypeScript
# sources directly (type stripping), so there is no build step.
FROM node:24-bookworm-slim

ENV NODE_ENV=production \
    PLAYWRIGHT_BROWSERS_PATH=/ms-playwright \
    PORT=8090 \
    PROFILES_DIR=/data/profiles

WORKDIR /app
RUN npm install --global pnpm@11.22.0
COPY package.json pnpm-lock.yaml ./
# Full Chromium (not only the headless shell) plus its system libraries.
RUN pnpm install --frozen-lockfile --prod \
    && pnpm exec playwright install --with-deps --no-shell chromium \
    && rm -rf /var/lib/apt/lists/* /root/.cache

COPY src ./src
RUN mkdir -p /data/profiles && chown -R node:node /data

VOLUME ["/data/profiles"]
EXPOSE 8090
USER node
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["node", "-e", "fetch('http://127.0.0.1:'+process.env.PORT+'/health').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
CMD ["node", "src/main.ts"]
