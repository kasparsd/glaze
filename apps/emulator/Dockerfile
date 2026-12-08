# Build from the repository root (npm workspaces):
#   docker build -f apps/emulator/Dockerfile .        (or: docker compose up)
FROM node:24-alpine

WORKDIR /repo
ENV NODE_ENV=production

# Workspace manifests first, so the dependency layer caches across source edits.
COPY package.json package-lock.json ./
COPY apps/emulator/package.json apps/emulator/
COPY packages/protocol-ts/package.json packages/protocol-ts/
# Every workspace manifest must be present for `npm ci` to accept the lockfile.
COPY apps/mocks/package.json apps/mocks/
RUN npm ci --omit=dev --workspace @glaze/emulator --no-audit --no-fund

# TypeScript source runs directly: Node 24 strips types natively (no build step).
# The server decodes uploads with the canonical codec, so protocol-ts source ships too.
COPY packages/protocol-ts/src packages/protocol-ts/src
COPY apps/emulator/tsconfig.json apps/emulator/
COPY apps/emulator/src apps/emulator/src
COPY apps/emulator/scripts apps/emulator/scripts

WORKDIR /repo/apps/emulator
ENV PORT=8080
ENV BZ_DATA_DIR=/data
EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=15s --timeout=3s --retries=5 \
  CMD wget -qO- http://127.0.0.1:8080/healthz || exit 1

CMD ["node", "--disable-warning=ExperimentalWarning", "src/server.ts"]
