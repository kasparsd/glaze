FROM node:24-alpine

WORKDIR /app
ENV NODE_ENV=production

COPY package.json ./
# Runtime deps (express, morgan) are vendored to avoid a build-time network
# dependency. Refresh with: `cd backend && npm install`.
COPY node_modules ./node_modules

# TypeScript source is executed directly: Node 24 strips types natively,
# so there is no build/transpile step and no ts-node/tsx at runtime.
COPY tsconfig.json ./
COPY src ./src
COPY scripts ./scripts

ENV PORT=8080
ENV BZ_DATA_DIR=/data
EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=15s --timeout=3s --retries=5 \
  CMD wget -qO- http://127.0.0.1:8080/healthz || exit 1

CMD ["node", "src/server.ts"]
